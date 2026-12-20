//! `fs/char_dev.c` subset (pinned v7.3.9): the character-device
//! number registry behind `alloc_chrdev_region` /
//! `unregister_chrdev_region` and the `cdev` registry behind
//! `cdev_init` / `cdev_add` / `cdev_del`.
//!
//! `find_dynamic_major` (char_dev.c:68): dynamic majors are
//! taken highest-first from 255 down to
//! `CHRDEV_MAJOR_DYN_END` (234), then from the extended
//! range 511 down to 384. Static majors (1..=233) are
//! pre-marked by this fixture's built-in drivers only via
//! explicit registration — the table starts empty here.
//!
//! Honest absences: `kobj_map` minor-range radix mapping
//! (overlap rejection is modeled as a range check on the
//! cdev list), cdev sysfs/device creation, and the
//! `WHITEOUT_DEV` (0) special case beyond the `dev == 0`
//! guard in `cdev_add`.

#![no_std]

pub const EINVAL: i32 = 22;
pub const ENOMEM: i32 = 12;
pub const EBUSY: i32 = 16;
pub const ENOENT: i32 = 2;

pub const CHRDEV_MAJOR_DYN_END: u32 = 234;
pub const CHRDEV_MAJOR_DYN_EXT_START: u32 = 511;
pub const CHRDEV_MAJOR_DYN_EXT_END: u32 = 384;
pub const MAX_MAJOR: u32 = 511;

pub const fn dev_major(dev: u64) -> u32 {
    (((dev >> 8) & 0xfff) | ((dev >> 32) & 0xfff000)) as u32
}

pub const fn dev_minor(dev: u64) -> u32 {
    ((dev & 0xff) | ((dev >> 12) & 0xfff00)) as u32
}

pub const fn mkdev(major: u32, minor: u32) -> u64 {
    // MKDEV (include/linux/kdev_t.h): major in bits 8..19,
    // minor low byte in bits 0..7, minor high bits in 20..31.
    (((major as u64 & 0xfff) << 8) & 0xfff00)
        | (minor as u64 & 0xff)
        | ((minor as u64 & 0xfff00) << 12)
}

/// A `struct char_device_struct` range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChrdevRegion {
    pub major: u32,
    pub baseminor: u32,
    pub count: u32,
    pub name: [u8; 32],
    pub name_len: usize,
}

/// A `struct cdev` (ops identity only: `hidraw_ops`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cdev {
    pub dev: u64,
    pub count: u32,
    pub ops_name: [u8; 32],
    pub ops_name_len: usize,
    pub initialized: bool,
    pub added: bool,
}

impl Cdev {
    pub const fn uninitialized() -> Self {
        Cdev {
            dev: 0,
            count: 0,
            ops_name: [0; 32],
            ops_name_len: 0,
            initialized: false,
            added: false,
        }
    }
}

/// `cdev_init` (char_dev.c:655): zero + bind the ops.
pub fn cdev_init(cdev: &mut Cdev, ops_name: &[u8]) {
    let mut fresh = Cdev::uninitialized();
    let n = ops_name.len().min(31);
    fresh.ops_name[..n].copy_from_slice(&ops_name[..n]);
    fresh.ops_name_len = n;
    fresh.initialized = true;
    *cdev = fresh;
}

pub struct CharDevTable {
    regions: [Option<ChrdevRegion>; 32],
    n_regions: usize,
    cdevs: [Option<Cdev>; 32],
    n_cdevs: usize,
}

impl Default for CharDevTable {
    fn default() -> Self {
        Self::new()
    }
}

impl CharDevTable {
    pub const fn new() -> Self {
        CharDevTable {
            regions: [const { None }; 32],
            n_regions: 0,
            cdevs: [const { None }; 32],
            n_cdevs: 0,
        }
    }

    fn major_in_use(&self, major: u32) -> bool {
        self.regions[..self.n_regions]
            .iter()
            .flatten()
            .any(|r| r.major == major)
    }

    /// `find_dynamic_major` (char_dev.c:68): scan 255..=234,
    /// then the extended 511..=384 range, highest first.
    pub fn find_dynamic_major(&self) -> Result<u32, i32> {
        for i in (CHRDEV_MAJOR_DYN_END..=255).rev() {
            if !self.major_in_use(i) {
                return Ok(i);
            }
        }
        for i in (CHRDEV_MAJOR_DYN_EXT_END..=CHRDEV_MAJOR_DYN_EXT_START).rev() {
            if !self.major_in_use(i) {
                return Ok(i);
            }
        }
        Err(EBUSY)
    }

    /// `alloc_chrdev_region` (char_dev.c:233) with `major == 0`
    /// dynamic allocation. Returns the allocated `dev_t`.
    pub fn alloc_chrdev_region(
        &mut self,
        baseminor: u32,
        count: u32,
        name: &[u8],
    ) -> Result<u64, i32> {
        if count == 0 || self.n_regions >= self.regions.len() {
            return Err(ENOMEM);
        }
        let major = self.find_dynamic_major()?;
        let mut region = ChrdevRegion {
            major,
            baseminor,
            count,
            name: [0; 32],
            name_len: 0,
        };
        let n = name.len().min(31);
        region.name[..n].copy_from_slice(&name[..n]);
        region.name_len = n;
        self.regions[self.n_regions] = Some(region);
        self.n_regions += 1;
        Ok(mkdev(major, baseminor))
    }

    /// `unregister_chrdev_region` (char_dev.c:342).
    pub fn unregister_chrdev_region(&mut self, dev: u64, count: u32) -> i32 {
        let major = dev_major(dev);
        let minor = dev_minor(dev);
        for i in 0..self.n_regions {
            if let Some(r) = &mut self.regions[i] {
                if r.major == major && r.baseminor == minor && r.count == count {
                    self.regions[i] = None;
                    // Compact.
                    for j in i..self.n_regions - 1 {
                        self.regions[j] = self.regions[j + 1];
                    }
                    self.n_regions -= 1;
                    self.regions[self.n_regions] = None;
                    return 0;
                }
            }
        }
        ENOENT
    }

    /// `cdev_add` (char_dev.c:476): rejects the whiteout dev
    /// and overlapping major/minor ranges.
    pub fn cdev_add(&mut self, cdev: &mut Cdev, dev: u64, count: u32) -> i32 {
        if dev == 0 {
            return EBUSY;
        }
        if !cdev.initialized {
            return EINVAL;
        }
        if self.n_cdevs >= self.cdevs.len() {
            return ENOMEM;
        }
        let major = dev_major(dev);
        let first = dev_minor(dev);
        for existing in self.cdevs[..self.n_cdevs].iter().flatten() {
            if dev_major(existing.dev) == major
                && first < dev_minor(existing.dev) + existing.count
                && dev_minor(existing.dev) < first + count
            {
                return EBUSY;
            }
        }
        cdev.dev = dev;
        cdev.count = count;
        cdev.added = true;
        self.cdevs[self.n_cdevs] = Some(*cdev);
        self.n_cdevs += 1;
        0
    }

    /// `cdev_del` (char_dev.c:508).
    pub fn cdev_del(&mut self, cdev: &Cdev) -> i32 {
        for i in 0..self.n_cdevs {
            if let Some(e) = &self.cdevs[i] {
                if e.dev == cdev.dev && e.count == cdev.count {
                    self.cdevs[i] = None;
                    for j in i..self.n_cdevs - 1 {
                        self.cdevs[j] = self.cdevs[j + 1];
                    }
                    self.n_cdevs -= 1;
                    self.cdevs[self.n_cdevs] = None;
                    return 0;
                }
            }
        }
        ENOENT
    }

    pub fn n_regions(&self) -> usize {
        self.n_regions
    }

    pub fn n_cdevs(&self) -> usize {
        self.n_cdevs
    }

    pub fn region(&self, i: usize) -> Option<ChrdevRegion> {
        self.regions.get(i).copied().flatten()
    }
}
