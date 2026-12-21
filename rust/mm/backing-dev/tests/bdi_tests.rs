//! bdi_init / wb_init / bdi_alloc host cells
//! (mm/backing-dev.c).

use backing_dev::*;

#[test]
fn bdi_init_fields() {
    let mut bdi = BackingDevInfo::default();
    assert_eq!(bdi_init(&mut bdi, 7, 12345), 0);
    assert_eq!(bdi.dev, None);
    assert_eq!(bdi.refcnt, 1);
    assert_eq!(bdi.min_ratio, 0);
    assert_eq!(bdi.max_ratio, 100 * BDI_RATIO_SCALE);
    assert_eq!(bdi.max_prop_frac, FPROP_FRAC_BASE);
    assert_eq!(bdi.last_bdp_sleep, 12345);
    assert!(bdi.cgwb_tree_initialized);
    // wb_init state.
    assert_eq!(bdi.wb.bdi, Some(7));
    assert_eq!(bdi.wb.last_old_flush, 12345);
    assert_eq!(bdi.wb.bw_time_stamp, 12345);
    assert_eq!(bdi.wb.balanced_dirty_ratelimit, INIT_BW);
    assert_eq!(bdi.wb.dirty_ratelimit, INIT_BW);
    assert_eq!(bdi.wb.write_bandwidth, INIT_BW);
    assert_eq!(bdi.wb.avg_write_bandwidth, INIT_BW);
    assert_eq!(bdi.wb.writeback_inodes, 0);
    assert!(bdi.wb.completions_initialized);
    assert!(bdi.wb.stats_initialized);
}

#[test]
fn bdi_alloc_defaults() {
    let bdi = bdi_alloc(3, 99).expect("alloc");
    assert_eq!(bdi.capabilities, BDI_CAP_WRITEBACK);
    assert_eq!(bdi.ra_pages, VM_READAHEAD_PAGES);
    assert_eq!(bdi.io_pages, VM_READAHEAD_PAGES);
    assert_eq!(bdi.wb.bdi, Some(3));
}

#[test]
fn init_seams() {
    assert_eq!(default_bdi_init(), Some("writeback"));
    assert_eq!(bdi_class_init(false), 0);
    assert_eq!(bdi_class_init(true), -17);
}
