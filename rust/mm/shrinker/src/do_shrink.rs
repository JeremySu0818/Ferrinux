//! `do_shrink_slab()` (mm/shrinker.c:378-465): the
//! reclaim scan loop — deferred-counter exchange, the
//! seeks delta math, batch scanning, and the deferred
//! re-arm. Callbacks are caller-supplied closures over
//! the value model (count_objects / scan_objects).

/// `SHRINK_BATCH` (include/linux/shrinker.h).
pub const SHRINK_BATCH: i64 = 1024;

/// The shrinker's deferred-scan state (the `nr_deferred`
/// atomic, single-nid model).
#[derive(Clone, Copy, Debug, Default)]
pub struct ShrinkerScanState {
    pub deferred: i64,
    /// `shrinker->batch` (0 = `SHRINK_BATCH`).
    pub batch: i64,
    /// `shrinker->seeks`.
    pub seeks: i32,
}

/// `do_shrink_slab()` (shrinker.c:378-465). `scan` is
/// the `scan_objects` callback: given `nr_to_scan`, it
/// returns `(freed, nr_scanned)`; `freed == SHRINK_STOP`
/// (`u64::MAX`) aborts the loop. Returns the total
/// freed, or `freeable` itself when it is 0 /
/// `SHRINK_EMPTY` (the early return).
pub fn do_shrink_slab(
    state: &mut ShrinkerScanState,
    freeable: i64,
    priority: u32,
    mut scan: impl FnMut(i64) -> (i64, i64),
) -> i64 {
    if freeable == 0 || freeable == (u64::MAX - 1) as i64 {
        return freeable;
    }
    let batch_size = if state.batch != 0 { state.batch } else { SHRINK_BATCH };
    // `xchg_nr_deferred`: take and zero.
    let nr = state.deferred;
    state.deferred = 0;
    let delta: i64 = if state.seeks != 0 {
        ((freeable >> priority) * 4) / state.seeks as i64
    } else {
        freeable / 2
    };
    let mut total_scan = (nr >> priority) + delta;
    total_scan = total_scan.min(2 * freeable);
    let mut freed: i64 = 0;
    let mut scanned: i64 = 0;
    while total_scan >= batch_size || total_scan >= freeable {
        let nr_to_scan = batch_size.min(total_scan);
        let (ret, nr_scanned) = scan(nr_to_scan);
        if ret == u64::MAX as i64 {
            break; // SHRINK_STOP
        }
        freed += ret;
        total_scan -= nr_scanned;
        scanned += nr_scanned;
    }
    let mut next_deferred = (nr + delta - scanned).max(0);
    next_deferred = next_deferred.min(2 * freeable);
    state.deferred += next_deferred; // add_nr_deferred
    freed
}
