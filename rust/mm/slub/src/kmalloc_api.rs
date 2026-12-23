// SPDX-License-Identifier: GPL-2.0-only
//! The public `kmalloc` family (include/linux/slab.h,
//! mm/slub.c:5475-5522, 6963-7060): `kmalloc`,
//! `kmalloc_node`, `kzalloc`, `kmalloc_array`, `kcalloc`,
//! `krealloc`.
//!
//! The allocation core is [`crate::sheaf::kmalloc_charge`]
//! (`__do_kmalloc_node`); this module adds the public
//! entry discipline: the `!size` → `ZERO_SIZE_PTR` gate
//! (before the charge, which fails loud on 0), the
//! `__GFP_ZERO` flag + slab-object zeroing, the
//! `kmalloc_array` overflow → NULL gate, and the
//! `krealloc` preserve / alloc-copy-free decision.
//!
//! Recorded boundaries: the `__GFP_ZERO` zeroing of large
//! allocations goes through `kasan_kmalloc_large` upstream
//! (KASAN off at the pin) — slab objects are zeroed here
//! through the backing; large-object `krealloc` growth
//! needs a byte copy the buddy memmap model does not
//! expose, so it fails loud instead of dropping data.

use buddy::BuddyObjModel;

use crate::geometry::PAGE_SIZE;
use crate::kmalloc::KMALLOC_MAX_CACHE_SIZE;
use crate::ksize::ZERO_SIZE_PTR;
use crate::sheaf::{kmalloc_charge, kmalloc_large, SlubState};
use crate::slab::{SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};
use crate::{gfp, large};

/// `kmalloc_node(size, flags, node)` (slab.h:1054+):
/// `!size` → `ZERO_SIZE_PTR`; the large branch; else the
/// `__do_kmalloc_node` charge.
#[allow(clippy::too_many_arguments)]
pub fn kmalloc_node(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    size: u32,
    gfp: u32,
    node: i32,
) -> Result<Option<u64>, SlabError> {
    if size == 0 {
        return Ok(Some(ZERO_SIZE_PTR));
    }
    let addr = if size > KMALLOC_MAX_CACHE_SIZE {
        kmalloc_large(state, model, zonelist, size, gfp, node)?
    } else {
        kmalloc_charge(state, model, zonelist, size, gfp, SLAB_ALLOC_DEFAULT, node)?
    };
    if let Some(addr) = addr {
        zero_if_requested(state, model, addr, size, gfp)?;
    }
    Ok(addr)
}

/// `kmalloc(size, flags)` (slab.h:1056): the BSP-node
/// `kmalloc_node`.
pub fn kmalloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    size: u32,
    gfp: u32,
) -> Result<Option<u64>, SlabError> {
    kmalloc_node(state, model, zonelist, size, gfp, NUMA_NO_NODE)
}

/// `kzalloc(size, flags)` (slab.h:1321): `kmalloc` with
/// `__GFP_ZERO` added.
pub fn kzalloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    size: u32,
    gfp: u32,
) -> Result<Option<u64>, SlabError> {
    kmalloc(state, model, zonelist, size, gfp | gfp::GFP_ZERO)
}

/// `kmalloc_array(n, size, flags)` (slab.h:1205-1213):
/// `check_mul_overflow` → NULL; else `kmalloc(n * size)`.
pub fn kmalloc_array(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    n: u32,
    size: u32,
    gfp: u32,
) -> Result<Option<u64>, SlabError> {
    let Some(bytes) = (n as u64)
        .checked_mul(size as u64)
        .filter(|&b| b <= u32::MAX as u64)
    else {
        return Ok(None);
    };
    kmalloc(state, model, zonelist, bytes as u32, gfp)
}

/// `kcalloc(n, size, flags)` (slab.h:1266): `kmalloc_array`
/// with `__GFP_ZERO` added.
pub fn kcalloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    n: u32,
    size: u32,
    gfp: u32,
) -> Result<Option<u64>, SlabError> {
    kmalloc_array(state, model, zonelist, n, size, gfp | gfp::GFP_ZERO)
}

/// `krealloc(p, new_size, flags)` (slub.c:6963-7060,
/// align 1): `!new_size` frees and returns `ZERO_SIZE_PTR`;
/// NULL/`ZERO_SIZE_PTR` behaves like `kmalloc`; a fitting
/// allocation is preserved; a larger one allocates, copies
/// `min(new_size, orig_size)` bytes, and frees the old
/// object. The `__GFP_THISNODE` node check is inert
/// (single node). Large-object growth fails loud (see the
/// module doc).
#[allow(clippy::too_many_arguments)]
pub fn krealloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    p: u64,
    new_size: u32,
    gfp: u32,
) -> Result<Option<u64>, SlabError> {
    if new_size == 0 {
        if p != 0 && p != ZERO_SIZE_PTR {
            // Resolve the owning cache for the slab branch.
            let cache_id = match crate::sheaf::virt_to_slab(state, p) {
                Ok((idx, _)) => state.table.entry(idx)?.cache_id,
                Err(SlabError::SlabNotFound(_)) => 0, // the large branch
                Err(e) => return Err(e),
            };
            large::kfree(state, model, zonelist, cache_id, p)?;
        }
        return Ok(Some(ZERO_SIZE_PTR));
    }
    if p == 0 || p == ZERO_SIZE_PTR {
        return kmalloc(state, model, zonelist, new_size, gfp);
    }
    // The capacity (ks) and the stored orig_size. Slab
    // objects: `get_orig_size` ≡ `object_size` without
    // debug tracking. Large objects: `page_size(page)`.
    let (ks, is_slab) = match crate::sheaf::virt_to_slab(state, p) {
        Ok((idx, _)) => {
            let e = state.table.entry(idx)?;
            // The owning cache's object_size (the bucket size).
            let cache_id = e.cache_id;
            let object_size = state.registry.get(cache_id)?.object_size;
            (object_size, true)
        }
        Err(SlabError::SlabNotFound(_)) => match state.large_kmalloc.base_at(p >> 12) {
            Some((_, order)) => (PAGE_SIZE << order, false),
            None => return Err(SlabError::KreallocUnknownObject(p)),
        },
        Err(e) => return Err(e),
    };
    if new_size <= ks {
        // The old object fits: preserve it (no free, no copy).
        return Ok(Some(p));
    }
    if !is_slab {
        // Growth needs a byte copy out of the buddy memmap,
        // which the model does not expose (see module doc).
        return Err(SlabError::KreallocLargeGrow(p));
    }
    // alloc_new: allocate, copy min(new_size, ks) bytes,
    // then free the old object (only on success).
    let Some(new) = kmalloc(state, model, zonelist, new_size, gfp)? else {
        return Ok(None);
    };
    copy_backing(state, model, p, new, core::cmp::min(new_size, ks))?;
    // The slab branch of `kfree` needs the owning cache id.
    let (idx, _) = crate::sheaf::virt_to_slab(state, p)?;
    let cache_id = state.table.entry(idx)?.cache_id;
    large::kfree(state, model, zonelist, cache_id, p)?;
    Ok(Some(new))
}

/// `__GFP_ZERO` zeroing of a slab-backed object (large
/// allocations take the kasan boundary — module doc).
fn zero_if_requested(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    addr: u64,
    size: u32,
    gfp: u32,
) -> Result<(), SlabError> {
    if gfp & gfp::GFP_ZERO == 0 {
        return Ok(());
    }
    if crate::sheaf::virt_to_slab(state, addr).is_err() {
        return Ok(());
    }
    let mut remaining = size as usize;
    let mut off = 0usize;
    while remaining > 0 {
        let chunk = remaining.min(256);
        let zeros = [0u8; 256];
        state
            .table
            .write_bytes(&mut model.page_data, addr + off as u64, &zeros[..chunk])?;
        off += chunk;
        remaining -= chunk;
    }
    Ok(())
}

/// Byte copy between two slab-backed objects (the
/// `memcpy(ret, p, min(new_size, orig_size))` of
/// `__do_krealloc`'s alloc_new path).
fn copy_backing(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    src: u64,
    dst: u64,
    len: u32,
) -> Result<(), SlabError> {
    let mut remaining = len as usize;
    let mut off = 0usize;
    while remaining > 0 {
        let chunk = remaining.min(256);
        let mut buf = [0u8; 256];
        state
            .table
            .read_into(&model.page_data, src + off as u64, &mut buf[..chunk])?;
        state
            .table
            .write_bytes(&mut model.page_data, dst + off as u64, &buf[..chunk])?;
        off += chunk;
        remaining -= chunk;
    }
    Ok(())
}
