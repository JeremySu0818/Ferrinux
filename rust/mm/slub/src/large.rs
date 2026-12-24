// SPDX-License-Identifier: GPL-2.0-only
//! The large-kmalloc free path (mm/slub.c:6818-6891):
//! `free_large_kmalloc` + the `kfree` dispatch.
//!
//! `kmalloc_large` (in [`crate::sheaf`]) allocates order-N
//! compound pages directly from the buddy and records them
//! in `SlubState::large_kmalloc`. `kfree` frees a slab
//! object through `slab_free` when `page_slab(page)` is
//! non-NULL, and a large allocation through
//! `free_large_kmalloc` otherwise. The large free reverses
//! the allocation accounting: the `NR_SLAB_UNRECLAIMABLE_B`
//! delta, the `__SetPageLargeKmalloc` mark, and the buddy
//! pages (`free_frozen_pages`).
//!
//! The `WARN_ON_ONCE(!PageLargeKmalloc)` back-off is modeled
//! as a no-op return: freeing an address with no recorded
//! range frees nothing (double-free / wild-free safe), and
//! the `order == 0` warning is inert (the free still
//! proceeds). Failure atomicity follows `free_slab`: the
//! buddy return runs first, so a buddy error leaves the
//! range mark and the vmstat untouched for a retry.

use buddy::BuddyObjModel;

use crate::geometry::{PAGE_SHIFT, PAGE_SIZE};
use crate::sheaf::SlubState;
use crate::slab::SlabError;

/// `free_large_kmalloc(page, object)` (slub.c:6818-6838).
/// `object` is the allocation address (`base_pfn << 12` from
/// `kmalloc_large`); any address inside the recorded range
/// frees the whole range (the model's range identity).
pub fn free_large_kmalloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    object: u64,
) -> Result<(), SlabError> {
    let pfn = object >> PAGE_SHIFT;
    let Some((base_pfn, order)) = state.large_kmalloc.base_at(pfn) else {
        // `WARN_ON_ONCE(!PageLargeKmalloc(page))` + return.
        return Ok(());
    };
    // `free_frozen_pages(page, order)` first (see module doc);
    // the compound head is freed, not an interior page.
    model.free_page(base_pfn, order)?;
    // `mod_lruvec_page_state(NR_SLAB_UNRECLAIMABLE_B,
    //  -(PAGE_SIZE << order))` + `__ClearPageLargeKmalloc`.
    let bytes = (PAGE_SIZE as u64) << order;
    state.vmstat.unreclaimable_b = state.vmstat.unreclaimable_b.saturating_sub(bytes);
    let removed = state.large_kmalloc.remove(base_pfn);
    debug_assert!(removed);
    Ok(())
}

/// `kfree(object)` (slub.c:6869-6891): NULL is a no-op; a
/// slab object frees through [`crate::free::kmem_cache_free`];
/// an address with no slab frees through
/// [`free_large_kmalloc`]. `cache_id` is used only on the
/// slab branch (the model's cache-match discipline).
pub fn kfree(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
) -> Result<(), SlabError> {
    if object == 0 {
        // ZERO_OR_NULL_PTR.
        return Ok(());
    }
    match crate::sheaf::virt_to_slab(model, object) {
        Ok(_) => crate::free::kmem_cache_free(state, model, zonelist, cache_id, object),
        Err(SlabError::SlabNotFound(_)) => free_large_kmalloc(state, model, object),
        Err(e) => Err(e),
    }
}

/// `large_kmalloc_size(page)` (slub.c:6750-6765): the size
/// of a large allocation from its page, for the `__ksize`
/// back-off. Returns None when `pfn` is not a recorded
/// large allocation.
pub fn large_kmalloc_size(state: &SlubState, pfn: u64) -> Option<u32> {
    state
        .large_kmalloc
        .order_at(pfn)
        .map(|order| PAGE_SIZE << order)
}
