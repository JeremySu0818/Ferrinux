//! do_shrink_slab host cells (mm/shrinker.c:378-465).

use shrinker::do_shrink::{do_shrink_slab, ShrinkerScanState};

#[test]
fn empty_and_zero_freeable_return_immediately() {
    let mut st = ShrinkerScanState {
        deferred: 5,
        batch: 0,
        seeks: 0,
    };
    assert_eq!(do_shrink_slab(&mut st, 0, 0, |_| panic!("no scan")), 0);
    assert_eq!(
        do_shrink_slab(&mut st, (u64::MAX - 1) as i64, 0, |_| panic!("no scan")),
        (u64::MAX - 1) as i64
    );
    assert_eq!(st.deferred, 5); // untouched
}

#[test]
fn scans_batches_and_rearms_deferred() {
    let mut st = ShrinkerScanState {
        deferred: 100,
        batch: 10,
        seeks: 0,
    };
    // freeable 40, priority 0: delta = 20, total_scan = 120
    // capped at 80. Batches of 10, each freeing 10.
    let mut calls = 0;
    let freed = do_shrink_slab(&mut st, 40, 0, |nr_to_scan| {
        calls += 1;
        (nr_to_scan, nr_to_scan)
    });
    assert_eq!(freed, 80);
    assert_eq!(calls, 8);
    // next_deferred = max(100 + 20 - 80, 0) = 40, capped 80.
    assert_eq!(st.deferred, 40);
}

#[test]
fn shrink_stop_aborts() {
    let mut st = ShrinkerScanState {
        deferred: 0,
        batch: 10,
        seeks: 0,
    };
    let freed = do_shrink_slab(&mut st, 100, 0, |nr_to_scan| {
        if nr_to_scan > 50 {
            (u64::MAX as i64, 0) // SHRINK_STOP
        } else {
            (nr_to_scan, nr_to_scan)
        }
    });
    // total_scan = 50 (freeable/2), loop runs once (50 >=
    // batch), returns 50.
    assert_eq!(freed, 50);
}

#[test]
fn seeks_delta_math() {
    let mut st = ShrinkerScanState {
        deferred: 0,
        batch: 1024,
        seeks: 4,
    };
    // freeable 1000, priority 1: delta = (1000 >> 1) * 4 / 4
    // = 500; total_scan = 500 < batch and < freeable: no scan.
    let freed = do_shrink_slab(&mut st, 1000, 1, |_| panic!("no scan"));
    assert_eq!(freed, 0);
    // deferred re-arms to 500.
    assert_eq!(st.deferred, 500);
}
