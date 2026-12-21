//! Backing-device / writeback core subset — `mm/backing-dev.c`
//! (pinned v7.3.9): `bdi_init`, `cgwb_bdi_init`, `wb_init`,
//! `bdi_alloc`, `default_bdi_init`, `bdi_class_init`.
//!
//! Recorded absences: the writeback workfn / dirty-throttling
//! engine (`wb_workfn`, `balance_dirty_pages`), cgroup
//! writeback tree operations (the `cgwb_tree` radix tree is
//! modelled as initialized state only), `fprop_local_*` /
//! `percpu_counter_init_many` allocation bodies (seams that
//! succeed for GFP_KERNEL in this model), and the `bdi` sysfs
//! attribute group (`bdi_debug_init` debugfs legs).

#![no_std]
#![deny(warnings)]

pub const BDI_RATIO_SCALE: u32 = 10_000;
pub const FPROP_FRAC_SHIFT: u32 = 10;
pub const FPROP_FRAC_BASE: u64 = 1 << FPROP_FRAC_SHIFT;
pub const INIT_BW: u64 = 25_600; // MB_TO_PAGES(100)
pub const VM_READAHEAD_PAGES: u64 = 32; // SZ_128K / PAGE_SIZE
pub const BDI_CAP_WRITEBACK: u32 = 1 << 0;
pub const NR_WB_STAT_ITEMS: usize = 12;

/// `struct bdi_writeback` (mm/backing-dev.c) — the state
/// `wb_init` establishes.
#[derive(Clone, Debug, Default)]
pub struct BdiWriteback {
    pub bdi: Option<usize>,
    pub last_old_flush: u64,
    pub writeback_inodes: i64,
    pub bw_time_stamp: u64,
    pub balanced_dirty_ratelimit: u64,
    pub dirty_ratelimit: u64,
    pub write_bandwidth: u64,
    pub avg_write_bandwidth: u64,
    pub completions_initialized: bool,
    pub stats_initialized: bool,
    pub state: u32, // WB_* bit flags; 0 at init
}

/// `struct backing_dev_info` (include/linux/backing-dev.h)
/// — the `bdi_init` state subset.
#[derive(Clone, Debug, Default)]
pub struct BackingDevInfo {
    pub dev: Option<usize>,
    pub refcnt: u32,
    pub min_ratio: u32,
    pub max_ratio: u32,
    pub max_prop_frac: u64,
    pub last_bdp_sleep: u64,
    pub capabilities: u32,
    pub ra_pages: u64,
    pub io_pages: u64,
    pub wb: BdiWriteback,
    pub cgwb_tree_initialized: bool,
}

/// `wb_init()` (backing-dev.c:515-554): zero the wb, bind
/// the bdi, seed the bandwidth state from `jiffies` (the
/// caller-supplied clock), then the fprop/percpu init
/// seams. Returns 0 on success (seams succeed for
/// GFP_KERNEL in this model).
pub fn wb_init(wb: &mut BdiWriteback, bdi_id: usize, jiffies: u64) -> i32 {
    *wb = BdiWriteback::default();
    wb.bdi = Some(bdi_id);
    wb.last_old_flush = jiffies;
    wb.bw_time_stamp = jiffies;
    wb.balanced_dirty_ratelimit = INIT_BW;
    wb.dirty_ratelimit = INIT_BW;
    wb.write_bandwidth = INIT_BW;
    wb.avg_write_bandwidth = INIT_BW;
    // `fprop_local_init_percpu` + `percpu_counter_init_many`
    // seams: succeed for GFP_KERNEL.
    wb.completions_initialized = true;
    wb.stats_initialized = true;
    0
}

/// `cgwb_bdi_init()` (backing-dev.c:834-850): radix tree +
/// mutex/rwsem init, then `wb_init`; the root cgroup css
/// bindings are recorded as the initialized flags.
pub fn cgwb_bdi_init(bdi: &mut BackingDevInfo, bdi_id: usize, jiffies: u64) -> i32 {
    bdi.cgwb_tree_initialized = true;
    wb_init(&mut bdi.wb, bdi_id, jiffies)
}

/// `bdi_init()` (backing-dev.c:1008-1022).
pub fn bdi_init(bdi: &mut BackingDevInfo, bdi_id: usize, jiffies: u64) -> i32 {
    bdi.dev = None;
    bdi.refcnt = 1; // kref_init
    bdi.min_ratio = 0;
    bdi.max_ratio = 100 * BDI_RATIO_SCALE;
    bdi.max_prop_frac = FPROP_FRAC_BASE;
    bdi.last_bdp_sleep = jiffies;
    cgwb_bdi_init(bdi, bdi_id, jiffies)
}

/// `bdi_alloc()` (backing-dev.c:1024-1041): kzalloc + bdi_init
/// + the writeback defaults. `None` on init failure.
pub fn bdi_alloc(bdi_id: usize, jiffies: u64) -> Option<BackingDevInfo> {
    let mut bdi = BackingDevInfo::default();
    if bdi_init(&mut bdi, bdi_id, jiffies) != 0 {
        return None;
    }
    bdi.capabilities = BDI_CAP_WRITEBACK;
    bdi.ra_pages = VM_READAHEAD_PAGES;
    bdi.io_pages = VM_READAHEAD_PAGES;
    Some(bdi)
}

/// `default_bdi_init()` (backing-dev.c:492-500): the
/// "writeback" workqueue allocation. Returns the queue
/// name on success (allocation seam).
pub fn default_bdi_init() -> Option<&'static str> {
    Some("writeback")
}

/// `bdi_class_init()` (backing-dev.c:476-488): class
/// registration + `bdi_debug_init` (seams). Returns 0 when
/// the class is not yet registered in this model.
pub fn bdi_class_init(registered: bool) -> i32 {
    if registered {
        -17 // -EEXIST-style refusal: already registered
    } else {
        0
    }
}
