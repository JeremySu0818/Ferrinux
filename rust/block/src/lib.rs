//! Block-device layer substrate — the registration/queue/disk
//! machinery the `loop` driver (and the next driver clusters) need
//! at boot: the miscdevice registry (drivers/char/misc.c), the
//! blkdev major registry (block/genhd.c `__register_blkdev`), the
//! blk-mq tag-set/disk allocation shape (block/blk-mq*.c) and
//! `add_disk` (block/genhd.c).
//!
//! Scope: registration state only. The request path (blk-mq
//! submission, elevator, I/O completion) is not exercised by any
//! boot-era consumer and stays out of this crate until a driver
//! unit needs it. Errors are kernel-style negative errnos.
//!
//! Pinned 7.3.9 facts: miscdevice major is 10 (MISC_MAJOR);
//! blkdev major space is 256 majors (MAJOR_MASK); a gendisk's
//! `minors` is the partition-minor stride (loop: `1 << part_shift`).

#![no_std]

/// `-EBUSY` (errno.h): a registration slot is already taken.
pub const EBUSY: i32 = -16;
/// `-ENOMEM` (errno.h): fixed-capacity registry exhausted.
pub const ENOMEM: i32 = -12;
/// `-EEXIST` (errno.h): the requested id is already present.
pub const EEXIST: i32 = -17;
/// `-EINVAL` (errno.h): invalid registration argument.
pub const EINVAL: i32 = -22;
/// `-ENODEV` (errno.h): not present (unregister of an absent entry).
pub const ENODEV: i32 = -19;

/// MISC_MAJOR (include/linux/miscdevice.h): the miscdevice major.
pub const MISC_MAJOR: u32 = 10;
/// MAJOR_MASK (include/linux/kdev_t.h): 256 majors (MAJOR_SHIFT 8).
pub const MAJOR_MASK: u32 = 0xff;
/// Fixed registry capacities (boot-era pins; the golden family
/// registers a handful of entries — exhaustion is a sentinel).
pub const MISC_SLOTS: usize = 64;
pub const BLKDEV_SLOTS: usize = 32;
pub const DISK_SLOTS: usize = 128;

// ---------------------------------------------------------------------
// miscdevice registry (drivers/char/misc.c: misc_register /
// misc_deregister).
// ---------------------------------------------------------------------

/// `struct miscdevice` (include/linux/miscdevice.h) — the fields
/// the boot eras carry: `minor` + `name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiscDevice {
    pub minor: u32,
    pub name: &'static str,
}

impl MiscDevice {
    pub const fn new(minor: u32, name: &'static str) -> Self {
        MiscDevice { minor, name }
    }
}

/// The miscdevice table (misc_minors[] in C): registration by
/// minor, unique-minor enforcement.
#[derive(Clone, Debug)]
pub struct MiscRegistry {
    slots: [Option<MiscDevice>; MISC_SLOTS],
}

impl Default for MiscRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl MiscRegistry {
    pub const fn new() -> Self {
        MiscRegistry {
            slots: [None; MISC_SLOTS],
        }
    }

    /// `misc_register` (misc.c:163-202): minor uniqueness is the
    /// registration gate (a duplicate minor is -EBUSY; C also
    /// checks the device name, which is unique per minor here).
    /// Returns 0 on success.
    pub fn register(&mut self, dev: &MiscDevice) -> Result<(), i32> {
        if dev.minor >= 256 {
            return Err(EINVAL);
        }
        if self
            .slots
            .iter()
            .any(|s| s.is_some_and(|d| d.minor == dev.minor))
        {
            return Err(EBUSY);
        }
        if let Some(slot) = self.slots.iter_mut().find(|s| s.is_none()) {
            *slot = Some(*dev);
            Ok(())
        } else {
            Err(ENOMEM)
        }
    }

    /// `misc_deregister` (misc.c:204-225): remove by minor.
    pub fn deregister(&mut self, minor: u32) -> Result<(), i32> {
        match self
            .slots
            .iter_mut()
            .find(|s| s.is_some_and(|d| d.minor == minor))
        {
            Some(slot) => {
                *slot = None;
                Ok(())
            }
            None => Err(ENODEV),
        }
    }

    /// The registered device for a minor (the /dev lookup leg).
    pub fn find(&self, minor: u32) -> Option<MiscDevice> {
        self.slots
            .iter()
            .flatten()
            .find(|d| d.minor == minor)
            .copied()
    }

    /// Number of registered misc devices.
    pub fn count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }
}

// ---------------------------------------------------------------------
// blkdev major registry (block/genhd.c: __register_blkdev /
// unregister_blkdev).
// ---------------------------------------------------------------------

/// `struct blkdev_init` (genhd.c): major + name (+ the probe hook
/// slot the boot eras don't exercise).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlkdevInit {
    pub major: u32,
    pub name: &'static str,
}

/// The blkdev major table (genhd.c `blkdevs[]`).
#[derive(Clone, Debug)]
pub struct BlkDevRegistry {
    slots: [Option<BlkdevInit>; BLKDEV_SLOTS],
}

impl Default for BlkDevRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl BlkDevRegistry {
    pub const fn new() -> Self {
        BlkDevRegistry {
            slots: [None; BLKDEV_SLOTS],
        }
    }

    /// `__register_blkdev` (genhd.c:1399-1440): duplicate major is
    /// -EBUSY; a major above MAJOR_MASK is -EINVAL.
    pub fn register(&mut self, major: u32, name: &'static str) -> Result<(), i32> {
        if major > MAJOR_MASK {
            return Err(EINVAL);
        }
        if self
            .slots
            .iter()
            .any(|s| s.is_some_and(|d| d.major == major))
        {
            return Err(EBUSY);
        }
        if let Some(slot) = self.slots.iter_mut().find(|s| s.is_none()) {
            *slot = Some(BlkdevInit { major, name });
            Ok(())
        } else {
            Err(ENOMEM)
        }
    }

    /// `unregister_blkdev` (genhd.c:1442-1459).
    pub fn unregister(&mut self, major: u32) -> Result<(), i32> {
        match self
            .slots
            .iter_mut()
            .find(|s| s.is_some_and(|d| d.major == major))
        {
            Some(slot) => {
                *slot = None;
                Ok(())
            }
            None => Err(ENODEV),
        }
    }

    pub fn find(&self, major: u32) -> Option<BlkdevInit> {
        self.slots
            .iter()
            .flatten()
            .find(|d| d.major == major)
            .copied()
    }

    pub fn count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }
}

// ---------------------------------------------------------------------
// blk-mq tag set + gendisk (block/blk-mq.c / block/genhd.c).
// ---------------------------------------------------------------------

/// `struct blk_mq_tag_set` (include/linux/blk-mq.h) — the
/// allocation-shape fields the boot drivers set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagSet {
    pub nr_hw_queues: usize,
    pub queue_depth: u32,
    pub flags: u32,
}

impl TagSet {
    pub const fn new(nr_hw_queues: usize, queue_depth: u32, flags: u32) -> Self {
        TagSet {
            nr_hw_queues,
            queue_depth,
            flags,
        }
    }
}

/// `BLK_MQ_F_STACKING` (blk-mq.h) — the loop tag set's flag.
pub const BLK_MQ_F_STACKING: u32 = 1 << 0;
/// `BLK_MQ_F_NO_SCHED_BY_DEFAULT` (blk-mq.h).
pub const BLK_MQ_F_NO_SCHED_BY_DEFAULT: u32 = 1 << 1;

/// `struct queue_limits` (block/blk-settings.h) — the boot-era
/// field set: the historic `max_hw_sectors` cap the loop driver
/// sets (loop.c:2026-2032).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueLimits {
    pub max_hw_sectors: u32,
}

impl QueueLimits {
    pub const fn new(max_hw_sectors: u32) -> Self {
        QueueLimits { max_hw_sectors }
    }
}

/// `struct gendisk` (include/linux/genhd.h) — the boot-era fields:
/// major / first_minor / minors / disk_name / queue / state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gendisk {
    pub major: u32,
    pub first_minor: u32,
    pub minors: u32,
    pub disk_name: [u8; 32],
    pub max_hw_sectors: u32,
    pub nr_hw_queues: usize,
    pub suppress_part_scan: bool,
}

impl Gendisk {
    /// `blk_mq_alloc_disk` shape: build the disk from the tag set
    /// and limits (the queue reference in C is `disk->queue`; here
    /// the queue parameters ride along on the disk record).
    pub fn alloc_disk(tag_set: &TagSet, limits: &QueueLimits) -> Self {
        Gendisk {
            major: 0,
            first_minor: 0,
            minors: 0,
            disk_name: [0; 32],
            max_hw_sectors: limits.max_hw_sectors,
            nr_hw_queues: tag_set.nr_hw_queues,
            suppress_part_scan: false,
        }
    }

    /// `sprintf(disk->disk_name, "loop%d", i)` — the name leg.
    pub fn set_name(&mut self, name: &[u8]) {
        let n = name.len().min(31);
        self.disk_name[..n].copy_from_slice(&name[..n]);
        self.disk_name[n] = 0;
    }

    pub fn name_str(&self) -> &[u8] {
        let end = self.disk_name.iter().position(|&b| b == 0).unwrap_or(32);
        &self.disk_name[..end]
    }
}

/// The registered-disk list (`bdev_disk` / `gendisk` iteration in
/// C) with `add_disk` uniqueness (major, first_minor).
#[derive(Clone, Debug)]
pub struct DiskList {
    disks: [Option<Gendisk>; DISK_SLOTS],
}

impl Default for DiskList {
    fn default() -> Self {
        Self::new()
    }
}

impl DiskList {
    pub const fn new() -> Self {
        DiskList {
            disks: [None; DISK_SLOTS],
        }
    }

    /// `add_disk` (genhd.c:1188-1270): duplicate (major,
    /// first_minor) is -EBUSY; a full table is -ENOMEM.
    pub fn add_disk(&mut self, disk: &Gendisk) -> Result<(), i32> {
        if disk.major > MAJOR_MASK || disk.minors == 0 {
            return Err(EINVAL);
        }
        if self
            .disks
            .iter()
            .any(|d| d.is_some_and(|x| x.major == disk.major && x.first_minor == disk.first_minor))
        {
            return Err(EBUSY);
        }
        if let Some(slot) = self.disks.iter_mut().find(|s| s.is_none()) {
            *slot = Some(*disk);
            Ok(())
        } else {
            Err(ENOMEM)
        }
    }

    /// `del_gendisk` (genhd.c:1301-1326).
    pub fn del_disk(&mut self, major: u32, first_minor: u32) -> Result<(), i32> {
        match self
            .disks
            .iter_mut()
            .find(|d| d.is_some_and(|x| x.major == major && x.first_minor == first_minor))
        {
            Some(slot) => {
                *slot = None;
                Ok(())
            }
            None => Err(ENODEV),
        }
    }

    pub fn find(&self, major: u32, first_minor: u32) -> Option<Gendisk> {
        self.disks
            .iter()
            .flatten()
            .find(|d| d.major == major && d.first_minor == first_minor)
            .copied()
    }

    /// All registered disks in registration order.
    pub fn all(&self) -> impl Iterator<Item = Gendisk> + '_ {
        self.disks.iter().flatten().copied()
    }

    pub fn count(&self) -> usize {
        self.disks.iter().filter(|s| s.is_some()).count()
    }
}

/// The whole block-layer state the payload keeps (one global).
#[derive(Clone, Debug)]
pub struct BlockState {
    pub misc: MiscRegistry,
    pub blkdevs: BlkDevRegistry,
    pub disks: DiskList,
}

impl Default for BlockState {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockState {
    pub const fn new() -> Self {
        BlockState {
            misc: MiscRegistry::new(),
            blkdevs: BlkDevRegistry::new(),
            disks: DiskList::new(),
        }
    }
}
