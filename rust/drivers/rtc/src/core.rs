//! `drivers/rtc/core.c` + `class.c` — the `rtc_class` and the
//! `rtc_device` ida registry (rtc_allocate_device's naming + the
//! register leg), pinned v7.3.9.
//!
//! The base device-model registration (device_initialize/device_add
//! over `base`'s DeviceModel + KobjectTable, class glue under
//! `rtc_class`) runs in the payload era like the F.10b input-class
//! precedent; THIS module owns the RTC-core state: the ida
//! (`ida_alloc(&rtc_ida)` → the `rtc%d` name, core.c
//! `dev_set_name`), the per-device tuning fields and their
//! upstream defaults.

/// `rtc_class` (class.c:203-206): a static `const struct class`
/// registered by `rtc_init` (class.c:493 subsys_initcall) via
/// `class_register`. The payload registers the identical name with
/// the base class core; the `pm` field is the later-PM-era
/// `SIMPLE_DEV_PM_OPS` (recorded out-of-model).
pub const RTC_CLASS_NAME: &[u8] = b"rtc";

/// ≙ `const struct class rtc_class` (class.c:203-206) as the base
/// class core's `ClassType` (name leg live; `pm` is the recorded
/// PM-era obligation).
pub static RTC_CLASS: base::model::ClassType = base::model::ClassType {
    name: RTC_CLASS_NAME,
};

/// `RTC_DEV_MAX` (drivers/rtc/dev.c:21: "16 RTCs should be enough
/// for everyone...") — the `alloc_chrdev_region(&rtc_devt, 0,
/// RTC_DEV_MAX, "rtc")` count (dev.c:573) and the model's device
/// table capacity (the `ida_alloc` stand-in).
pub const RTC_DEV_MAX: usize = 16;

/// Defaults set by `rtc_allocate_device` (core.c:224-231):
/// `set_offset_nsec = NSEC_PER_SEC + 5 * NSEC_PER_MSEC`,
/// `irq_freq = 1`, `max_user_freq = 64` — "drivers can revise
/// this default after allocating the device".
pub const ALLOC_SET_OFFSET_NSEC: i64 = 1_000_000_000 + 5_000_000;
pub const ALLOC_IRQ_FREQ: u32 = 1;
pub const ALLOC_MAX_USER_FREQ: u32 = 64;

/// SECS_PER_DAY / SECS_PER_MONTH / SECS_PER_YEAR - 1 — the
/// `alarm_offset_max` selects (rtc-cmos.c:1057-1062; the macros at
/// :1036-1038: MONTH is 28 days, YEAR 365 days).
pub const SECS_PER_DAY: u64 = 24 * 60 * 60;
pub const SECS_PER_MONTH: u64 = 28 * 86_400;
pub const SECS_PER_YEAR: u64 = 365 * 86_400;

/// The modelled `struct rtc_device` (the fields the boot era
/// populates and the gates assert; the char-dev devt is UNOBSERVABLE
/// on the golden family — its major flows only through dev_dbg — so
/// it is recorded, never asserted).
#[derive(Clone, Copy)]
pub struct RtcDevice {
    pub used: bool,
    /// `rtc->id` — the ida number feeding the `rtc%d` name
    /// (core.c dev_set_name).
    pub id: usize,
    /// The rendered device name ("rtc0").
    pub name: [u8; 8],
    pub name_len: u8,
    /// device_initialize (the base device_add runs separately in
    /// the payload's model tables).
    pub initialized: bool,
    /// `rtc_register_device` completed (class link, cdev_device_add,
    /// the "registered as" print) — class.c:429-433's print is the
    /// observable edge of this flag.
    pub registered: bool,
    /// RTC_FEATURE_ALARM (core.c clear_bit from
    /// `!ops->set_alarm`/no-alarm legs; cmos_do_probe's
    /// `else if (!cmos_use_acpi_alarm()) clear_bit`).
    pub feature_alarm: bool,
    /// RTC_FEATURE_CORRECTION — class.c:407-409
    /// `if (rtc->ops->set_offset) set_bit`: the cmos ops have NO
    /// `set_offset`, so this stays CLEAR on the fixture.
    pub feature_correction: bool,
    /// `rtc->ops` installed (cmos_do_probe: `cmos_rtc.rtc->ops =
    /// &cmos_rtc_ops` before register).
    pub ops_set: bool,
    pub irq_freq: u32,
    pub max_user_freq: u32,
    pub set_offset_nsec: i64,
    pub alarm_offset_max: u64,
    /// `rtc->char_dev` added via cdev_device_add (chrdev region
    /// "rtc"; the devt's major is the unobservable modelled value
    /// recorded above).
    pub cdev_added: bool,
    /// `rtc->irq_pending`/alarm state — boot-era: alarm READ from
    /// the hardware by `__rtc_read_alarm` + `rtc_initialize_alarm`
    /// (class.c:413-416). `alarm_hw_valid` = the read succeeded &
    /// validated; `alarm_enabled_hw` = the RTC_CONTROL AIE bit as
    /// read.
    pub alarm_hw_valid: bool,
    pub alarm_enabled_hw: bool,
}

impl RtcDevice {
    pub const EMPTY: RtcDevice = RtcDevice {
        used: false,
        id: 0,
        name: [0; 8],
        name_len: 0,
        initialized: false,
        registered: false,
        feature_alarm: true,
        feature_correction: false,
        ops_set: false,
        irq_freq: 0,
        max_user_freq: 0,
        set_offset_nsec: 0,
        alarm_offset_max: 0,
        cdev_added: false,
        alarm_hw_valid: false,
        alarm_enabled_hw: false,
    };
}

/// The `rtc_ida` + device table. `allocate` mirrors
/// `ida_alloc` + `dev_set_name("rtc%d")`; the table is the model's
/// fixed-capacity stand-in for the kzalloc'd devices.
pub struct RtcCore {
    pub devices: [RtcDevice; RTC_DEV_MAX],
    next_id: usize,
    /// `rtc_class` registered (class.c:485 class_register — the
    /// payload runs it at the subsys_initcall position via the base
    /// class core; the flag lets the allocate/register legs be
    /// gated on it).
    pub class_registered: bool,
    /// `alloc_chrdev_region(&rtc_devt, 0, RTC_DEV_MAX, "rtc")`
    /// completed (rtc_class_init; the MAJOR itself is unobservable
    /// — see RtcDevice).
    pub chrdev_region: bool,
}

impl RtcCore {
    pub const NEW: RtcCore = RtcCore {
        devices: [RtcDevice::EMPTY; RTC_DEV_MAX],
        next_id: 0,
        class_registered: false,
        chrdev_region: false,
    };

    /// `rtc_allocate_device` + `dev_set_name(&rtc->dev, "rtc%d",
    /// ida_alloc(..))` (core.c; the name is set at ALLOCATE time —
    /// which is why cmos_do_probe's `rename_region(ports,
    /// dev_name(&cmos_rtc.rtc->dev))` already sees "rtc0").
    /// `Err(ENOSPC)` models the ida exhaustion / -ENOMEM legs.
    pub fn allocate(&mut self, parent_used: bool) -> Result<usize, i32> {
        if !parent_used {
            return Err(-6); // ENXIO-ish caller guard: no parent device
        }
        if self.next_id >= RTC_DEV_MAX {
            return Err(-28); // ENOSPC (ida)
        }
        let id = self.next_id;
        self.next_id += 1;
        let d = &mut self.devices[id];
        *d = RtcDevice::EMPTY;
        d.used = true;
        d.id = id;
        let prefix = b"rtc";
        d.name[..3].copy_from_slice(prefix);
        let mut n = 3usize;
        // dev_set_name("rtc%d"): decimal render of id (RTC_DEV_MAX
        // 16 ⇒ up to two digits; name[8] leaves room).
        let mut tmp = [b'0'; 2];
        let mut t = 0usize;
        let mut v = id;
        loop {
            tmp[t] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
            t += 1;
        }
        while t != usize::MAX {
            d.name[n] = tmp[t];
            n += 1;
            t = t.wrapping_sub(1);
        }
        d.name_len = n as u8;
        d.initialized = true; // device_initialize
        d.irq_freq = ALLOC_IRQ_FREQ;
        d.max_user_freq = ALLOC_MAX_USER_FREQ;
        d.set_offset_nsec = ALLOC_SET_OFFSET_NSEC;
        Ok(id)
    }

    pub fn name(&self, id: usize) -> &[u8] {
        let d = &self.devices[id];
        &d.name[..d.name_len as usize]
    }

    /// The state edge behind class.c:429-433's
    /// `dev_info(rtc->dev.parent, "registered as %s\n", ...)`.
    pub fn mark_registered(&mut self, id: usize) {
        self.devices[id].registered = true;
        self.devices[id].cdev_added = true;
    }
}
