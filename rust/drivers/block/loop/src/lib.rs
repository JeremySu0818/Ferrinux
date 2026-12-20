//! Loop block driver — the `loop_init` registration era
//! (drivers/block/loop.c:2272-2316, `module_init` device_initcall,
//! pinned v7.3.9) plus `loop_add` (loop.c:2025-2162) at the
//! registration level: `misc_register` of `loop-control`,
//! `__register_blkdev(LOOP_MAJOR, "loop")` and the pre-created
//! `max_loop` gendisks (tag set + `blk_mq_alloc_disk` + `add_disk`).
//!
//! Scope: the boot-visible registration surface. The I/O path
//! (`loop_configure`, `loop_transfer`, the loop thread) is never
//! exercised at boot and is the next sub-unit (recorded honest
//! absence in the F.23 design note). The print ("loop: module
//! loaded") is emitted by the payload caller only after
//! `loop_init` returns Ok, exactly as C prints it last.
//!
//! Pinned config (defconfig-20261217T021654Z/.config):
//! `CONFIG_BLK_DEV_LOOP=y`, `CONFIG_BLK_DEV_LOOP_MIN_COUNT=8`.
//! `max_part` defaults to 0 (part_shift 0); `max_loop` defaults to
//! `CONFIG_BLK_DEV_LOOP_MIN_COUNT`.

#![no_std]

use block::{
    BlockState, Gendisk, MiscDevice, QueueLimits, TagSet, BLK_MQ_F_NO_SCHED_BY_DEFAULT,
    BLK_MQ_F_STACKING, EEXIST, EINVAL, ENOMEM,
};

/// `LOOP_MAJOR` (include/uapi/linux/major.h).
pub const LOOP_MAJOR: u32 = 7;
/// `LOOP_CTRL_MINOR` (include/uapi/linux/loop.h).
pub const LOOP_CTRL_MINOR: u32 = 237;
/// `LOOP_DEFAULT_HW_Q_DEPTH` (loop.c:92).
pub const LOOP_DEFAULT_HW_Q_DEPTH: u32 = 128;
/// `DISK_MAX_PARTS` (include/linux/blkdev.h:58).
pub const DISK_MAX_PARTS: u32 = 256;
/// `MINORBITS` (include/linux/kdev_t.h:7).
pub const MINORBITS: u32 = 20;
/// The historic block max_sectors cap (loop.c:2026-2032).
pub const LOOP_MAX_HW_SECTORS: u32 = 2560;
/// `CONFIG_BLK_DEV_LOOP_MIN_COUNT` (pinned defconfig).
pub const DEFAULT_MAX_LOOP: u32 = 8;
/// Fixed device capacity (the idr space the boot era touches).
pub const MAX_DEVICES: usize = 256;

/// `fls` (include/asm-generic/bitops/builtin-__fls.h): the index
/// (1-based) of the most significant set bit.
pub fn fls(v: u32) -> u32 {
    if v == 0 {
        0
    } else {
        32 - v.leading_zeros()
    }
}

/// One `struct loop_device` (loop.c:150-...): the registration
/// fields the boot era sets. The I/O fields (lo_state, lo_file,
/// crypt, ...) are not boot-era state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopDevice {
    pub number: u32,
    pub major: u32,
    pub first_minor: u32,
    pub minors: u32,
    pub suppress_part_scan: bool,
}

/// The loop driver's module state (loop.c file statics).
#[derive(Clone, Debug)]
pub struct LoopState {
    pub max_part: u32,
    pub part_shift: u32,
    pub max_loop: u32,
    pub hw_queue_depth: u32,
    pub misc_registered: bool,
    pub blkdev_registered: bool,
    pub devices: [Option<LoopDevice>; MAX_DEVICES],
}

impl Default for LoopState {
    fn default() -> Self {
        Self::new()
    }
}

impl LoopState {
    pub const fn new() -> Self {
        LoopState {
            max_part: 0,
            part_shift: 0,
            max_loop: DEFAULT_MAX_LOOP,
            hw_queue_depth: LOOP_DEFAULT_HW_Q_DEPTH,
            misc_registered: false,
            blkdev_registered: false,
            devices: [None; MAX_DEVICES],
        }
    }

    /// `loop_add`'s idr lookup (loop_index_idr): an id already
    /// present is -EEXIST (the -ENOSPC → -EEXIST rewrite).
    fn id_in_use(&self, i: usize) -> bool {
        self.devices.get(i).is_some_and(Option::is_some)
    }

    /// `loop_add` (loop.c:2025-2162) at the registration level:
    /// allocate the device, take the specific id, build the tag
    /// set (nr_hw_queues 1, hw_queue_depth, STACKING |
    /// NO_SCHED_BY_DEFAULT), `blk_mq_alloc_disk` (limits:
    /// max_hw_sectors 2560), set the disk fields (major,
    /// first_minor = i << part_shift, minors = 1 << part_shift,
    /// name "loop%d", GD_SUPPRESS_PART_SCAN when part_shift == 0),
    /// then `add_disk`. Returns the device number on success.
    pub fn loop_add(&mut self, blk: &mut BlockState, i: u32) -> Result<u32, i32> {
        if i as usize >= MAX_DEVICES {
            return Err(ENOMEM);
        }
        if self.id_in_use(i as usize) {
            return Err(EEXIST);
        }
        let tag_set = TagSet::new(
            1,
            self.hw_queue_depth,
            BLK_MQ_F_STACKING | BLK_MQ_F_NO_SCHED_BY_DEFAULT,
        );
        let limits = QueueLimits::new(LOOP_MAX_HW_SECTORS);
        let mut disk = Gendisk::alloc_disk(&tag_set, &limits);
        disk.major = LOOP_MAJOR;
        disk.first_minor = i << self.part_shift;
        disk.minors = 1 << self.part_shift;
        disk.suppress_part_scan = self.part_shift == 0;
        let mut name = [0u8; 16];
        let mut n = 4usize; // "loop"
        name[..4].copy_from_slice(b"loop");
        let mut v = i;
        let mut digits = [0u8; 10];
        let mut nd = 0usize;
        if v == 0 {
            digits[nd] = b'0';
            nd += 1;
        }
        while v > 0 {
            digits[nd] = b'0' + (v % 10) as u8;
            v /= 10;
            nd += 1;
        }
        for d in digits[..nd].iter().rev() {
            name[n] = *d;
            n += 1;
        }
        disk.set_name(&name[..n]);
        blk.disks.add_disk(&disk)?;
        self.devices[i as usize] = Some(LoopDevice {
            number: i,
            major: LOOP_MAJOR,
            first_minor: disk.first_minor,
            minors: disk.minors,
            suppress_part_scan: disk.suppress_part_scan,
        });
        Ok(i)
    }
}

/// `loop_init` (loop.c:2272-2316) — the device_initcall era:
/// part_shift/max_part adjustment (max_part 0 ⇒ part_shift 0),
/// the DISK_MAX_PARTS and minor-space gates (-EINVAL),
/// `misc_register(&loop_misc)` (minor 237, "loop-control"),
/// `__register_blkdev(LOOP_MAJOR, "loop", loop_probe)`, then
/// `loop_add(i)` for `i in 0..max_loop` (pre-create). On any error
/// the partial registration is unwound in C's goto order
/// (misc_deregister on the blkdev failure) and the error is
/// returned — the caller prints nothing on failure.
pub fn loop_init(state: &mut LoopState, blk: &mut BlockState) -> Result<(), i32> {
    state.part_shift = 0;
    if state.max_part > 0 {
        state.part_shift = fls(state.max_part);
        state.max_part = (1u32 << state.part_shift) - 1;
    }
    if (1u32 << state.part_shift) > DISK_MAX_PARTS {
        return Err(EINVAL);
    }
    if state.max_loop > (1u32 << (MINORBITS - state.part_shift)) {
        return Err(EINVAL);
    }
    blk.misc
        .register(&MiscDevice::new(LOOP_CTRL_MINOR, "loop-control"))?;
    state.misc_registered = true;
    if let Err(e) = blk.blkdevs.register(LOOP_MAJOR, "loop") {
        // misc_out: unwind in C's goto order.
        let _ = blk.misc.deregister(LOOP_CTRL_MINOR);
        state.misc_registered = false;
        return Err(e);
    }
    state.blkdev_registered = true;
    for i in 0..state.max_loop {
        state.loop_add(blk, i)?;
    }
    Ok(())
}

/// `loop_exit` (loop.c:2318-2339) — the module_exit unwind
/// (unregister_blkdev + misc_deregister + loop_remove each).
/// Present for symmetry; boot never unloads the driver.
pub fn loop_exit(state: &mut LoopState, blk: &mut BlockState) {
    if state.blkdev_registered {
        let _ = blk.blkdevs.unregister(LOOP_MAJOR);
        state.blkdev_registered = false;
    }
    if state.misc_registered {
        let _ = blk.misc.deregister(LOOP_CTRL_MINOR);
        state.misc_registered = false;
    }
    for dev in state.devices.iter_mut() {
        if let Some(d) = dev.take() {
            let _ = blk.disks.del_disk(d.major, d.first_minor);
        }
    }
}
