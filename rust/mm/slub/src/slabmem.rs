// SPDX-License-Identifier: GPL-2.0-only
//! B4a: the `struct slab` mirror (include/linux/mm/slab.h — the
//! frozen tree v7.3.9 `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`).
//!
//! The pin has NO slab table. `struct slab` (mm/slab.h:116-141)
//! "Reuses the bits in struct page": the head page's 64-byte memmap
//! record, reinterpreted (`SLAB_MATCH` offset asserts;
//! `sizeof(struct slab) <= sizeof(struct page)`). The lookup is a
//! cast gated on the page type — `page_slab()` (mm/slab.h:172-182):
//! `compound_head`, `page_type >> 24 == PGTY_slab` (page-flags.h:908
//! `PGTY_slab = 0xf5`), cast. Metadata coverage is therefore the
//! memmap's: there is no slab-count bound anywhere in the pin.
//!
//! The slot map onto the DWARF-pinned `PageObj` (buddy `obj.rs`,
//! docs/design/backing-owned-pages.md §7.3):
//!
//! ```text
//! flags @0      SL_partial = PG_workingset (bit 9),
//!               SL_pfmemalloc = PG_active (bit 8)  (enum slab_flags,
//!               slub.c:193-198)
//! next @8       `slab_cache` — the model stores the registry id
//!               LEFT-SHIFTED 1 so bit 0 stays clear ("Ensure bit 0
//!               is clear", mm/slab.h:148 — bit 0 marks a PageTail)
//! prev @16      `slab_list.next`  (B4b — the partial chain; the
//!               [`PARTIAL_NULL`] link encoding, see below)
//! mapping @24   `slab_list.prev`  (B4b; `page->mapping = NULL` on
//!               free, slub.c:3529)
//! index @32     `freelist` — the model's INDEX encoding (the chain
//!               links are index-based; -1 = NULL)
//! private @40   `counters` = inuse:16 | objects:15 | frozen:1 (LE,
//!               mm/slab.h:82-97; `counters = 0`, slub.c:3483)
//! page_type @48 PGTY_SLAB (the membership tag)
//! ref_count @52 untouched by the slice
//! ```
//!
//! The order is NOT a slab field: `slab_order()`/`__free_slab` read
//! `compound_order(page)` (mm.h:1788-1795) — the PG_head gate +
//! `folio_large_order` = the SECOND page's flags low byte
//! (internal.h:764-777) — written by the buddy's __GFP_COMP prep
//! (page_alloc.c:1901-1902; [`crate::slab`] `alloc_slab_page`).

use crate::geometry::{PAGE_SHIFT, PAGE_SIZE};
use crate::slab::{MAX_OBJS_PER_SLAB, SlabError, object_address, object_index};
use buddy::{BuddyObjModel, PGTY_SLAB, PageData, PageObj};

/// slub.c:197 `SL_partial = PG_workingset` — the node-partial-list
/// membership flag (set_pair `set_node_partial_state`, slub.c:3596-3600).
pub const SL_PARTIAL: u64 = 1 << 9;

/// slub.c:197 `SL_pfmemalloc = PG_active` (`slab_test/set/clear_pfmemalloc`,
/// slub.c:637-650).
pub const SL_PFMEMALLOC: u64 = 1 << 8;

/// The frozen bit of the counters word (`counters = 0` init,
/// slub.c:3483; the slice never sets it — recorded).
pub const SL_FROZEN: u64 = 1 << 31;

fn head<'m>(model: &'m BuddyObjModel<'_>, base_pfn: u64) -> Result<&'m PageObj, SlabError> {
    model
        .memmap
        .page(base_pfn)
        .ok_or(SlabError::PfnUnbacked(base_pfn))
}

fn head_mut<'m>(
    model: &'m mut BuddyObjModel<'_>,
    base_pfn: u64,
) -> Result<&'m mut PageObj, SlabError> {
    model
        .memmap
        .page_mut(base_pfn)
        .ok_or(SlabError::PfnUnbacked(base_pfn))
}

/// The membership predicate: a live slab's head record carries
/// `PGTY_slab` (the `page_slab()` gate, mm/slab.h:177-181).
pub fn is_slab(model: &BuddyObjModel<'_>, base_pfn: u64) -> bool {
    model
        .memmap
        .page(base_pfn)
        .is_some_and(|p| p.page_type == PGTY_SLAB)
}

/// The membership gate (fail-loud carrier [`SlabError::SlabNotFound`]
/// for a non-slab pfn — the model's `page_slab()`-miss analogue).
fn gate(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<(), SlabError> {
    if is_slab(model, base_pfn) {
        Ok(())
    } else {
        Err(SlabError::SlabNotFound(base_pfn))
    }
}

/// `_compound_head` + the `page_slab()` gate for a kernel address
/// (the `virt_to_slab` analogue, mm/slab.h:206-209): the record's
/// `compound_info` (@ the `next` slot) bit 0 marks a tail and its
/// remaining bits are the block-alignment MASK
/// (`set_compound_head`, page-flags.h:257-281 — the mask form the
/// power-of-2 `struct page` selects); the head is the pfn whose
/// record carries `PGTY_slab`.
pub fn page_slab_of_addr(model: &BuddyObjModel<'_>, addr: u64) -> Result<u64, SlabError> {
    let pfn = addr >> PAGE_SHIFT;
    let info = head(model, pfn)?.next;
    let base_pfn = if info & 1 == 0 {
        pfn
    } else {
        let page_addr = model
            .memmap
            .table
            .addr_of_pfn(pfn)
            .ok_or(SlabError::PfnUnbacked(pfn))?;
        let head_addr = page_addr & info;
        model
            .memmap
            .pfn_of_addr(head_addr)
            .ok_or(SlabError::PfnUnbacked(pfn))?
    };
    gate(model, base_pfn)?;
    Ok(base_pfn)
}

/// `slab_order()` (mm/slab.h:211-214 → `folio_order`/
/// `folio_large_order`, mm.h:1764-1770, :1806-1815): the PG_head
/// gate on the head flags, then the SECOND page's flags low byte.
/// Order-0 (never compound-prepped, page_alloc.c:1901 `order &&`)
/// reads 0 with no second-page access.
pub fn order(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u32, SlabError> {
    gate(model, base_pfn)?;
    let flags = head(model, base_pfn)?.flags;
    if flags & buddy::PG_HEAD == 0 {
        return Ok(0);
    }
    let second = model
        .memmap
        .page(base_pfn + 1)
        .ok_or(SlabError::PfnUnbacked(base_pfn + 1))?;
    Ok((second.flags & 0xff) as u32)
}

/// The page-block byte extent (`slab_size`, mm/slab.h:216-219).
pub fn backing_len(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u64, SlabError> {
    Ok((PAGE_SIZE as u64) << order(model, base_pfn)?)
}

/// `slab->slab_cache` (the @8 slot; the model's LEFT-SHIFTED registry
/// id — see the module header).
pub fn cache_id(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u32, SlabError> {
    gate(model, base_pfn)?;
    Ok((head(model, base_pfn)?.next >> 1) as u32)
}

/// The `slab->slab_cache = s` RE-PARENT (the bootstrapped-descriptor
/// move — init_chain `bootstrap`'s re-parent walk, slub.c:8651-8657).
pub fn set_cache_id(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    cache_id: u32,
) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    head_mut(model, base_pfn)?.next = (cache_id as u64) << 1;
    Ok(())
}

/// The counters word split (`struct freelist_counters`,
/// mm/slab.h:82-97): `(inuse, objects, frozen)`.
fn counters(word: u64) -> (u32, u32, bool) {
    (
        (word & 0xffff) as u32,
        ((word >> 16) & 0x7fff) as u32,
        word & SL_FROZEN != 0,
    )
}

fn pack_counters(inuse: u32, objects: u32, frozen: bool) -> u64 {
    u64::from(inuse & 0xffff)
        | (u64::from(objects & 0x7fff) << 16)
        | if frozen { SL_FROZEN } else { 0 }
}

/// `slab->objects` (`allocate_slab`, slub.c:3485).
pub fn objects(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u32, SlabError> {
    gate(model, base_pfn)?;
    Ok(counters(head(model, base_pfn)?.private).1)
}

/// `slab->inuse` (the counters word).
pub fn inuse(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u32, SlabError> {
    gate(model, base_pfn)?;
    Ok(counters(head(model, base_pfn)?.private).0)
}

/// The counters word's `frozen` bit (SL_frozen — the `frozen()`
/// read on the `struct slab` overlay).
pub fn frozen(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<bool, SlabError> {
    gate(model, base_pfn)?;
    Ok(counters(head(model, base_pfn)?.private).2)
}

/// `slab->inuse = count` (`alloc_from_new_slab`, slub.c:4506).
pub fn set_inuse(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    inuse: u32,
) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    let e = head_mut(model, base_pfn)?;
    let (_, objects, frozen) = counters(e.private);
    e.private = pack_counters(inuse, objects, frozen);
    Ok(())
}

/// `slab->freelist` — the head as the model's object-index encoding
/// (-1 = NULL). The @32 slot stores the sign-extended index (the
/// pin stores the head ADDRESS inside the page block; the index
/// space reproduces the observable chain order exactly — the B2
/// record, docs/design/backing-owned-pages.md §4).
pub fn freelist_head(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<i32, SlabError> {
    gate(model, base_pfn)?;
    Ok(head(model, base_pfn)?.index as i64 as i32)
}

/// The freelist head set (`build_slab_freelist`,
/// `get_freelist_nofreeze`/`put_freelist` legs).
pub fn set_freelist_head(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    head_idx: i32,
) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    head_mut(model, base_pfn)?.index = head_idx as i64 as u64;
    Ok(())
}

/// `get_freelist_nofreeze(s, slab, &count)` (slub.c:4448-4465 —
/// `new.freelist = NULL`, `new.inuse = objects`, `count =
/// old.objects - old.inuse`). Returns `(head, count)`.
pub fn freelist_detach(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
) -> Result<(i32, u32), SlabError> {
    gate(model, base_pfn)?;
    let e = head_mut(model, base_pfn)?;
    let head_idx = e.index as i64 as i32;
    let (inuse_now, objs, frozen) = counters(e.private);
    e.index = -1i64 as u64;
    e.private = pack_counters(objs, objs, frozen);
    Ok((head_idx, objs - inuse_now))
}

/// `slab_test_node_partial` / the list-membership flag (SL_partial).
pub fn on_partial(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<bool, SlabError> {
    gate(model, base_pfn)?;
    Ok(head(model, base_pfn)?.flags & SL_PARTIAL != 0)
}

// ---------------------------------------------------------------------------
// B4b: the `slab_list` partial chain cells (@16/@24 slots, §7.3).
// ---------------------------------------------------------------------------

/// The partial-chain link value for the `n->partial` head sentinel /
/// the chain ends. Recorded pin reduction (docs/design/
/// backing-owned-pages.md §7.3, same family as the B4a freelist INDEX
/// encoding): the pin stores `struct list_head` links holding the C
/// `&list_head` identity addresses (the buddy `buddy_list` convention,
/// buddy `obj.rs` header); the model's links hold the neighbour's
/// head-page PFN — the record identity — and the `n->partial`
/// sentinel / NULL is [`PARTIAL_NULL`] (no memmap-backed pfn can be
/// `u64::MAX`). Chain ORDER, membership (the SL_partial bit) and the
/// list-corruption catches are identical; a raw link value is only
/// observable to the list macros under `n->list_lock` — exactly the
/// operations modeled here.
pub const PARTIAL_NULL: u64 = u64::MAX;

/// `slab->slab_list.next` — the `prev` union slot @16 (§7.3).
pub fn list_next(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u64, SlabError> {
    gate(model, base_pfn)?;
    Ok(head(model, base_pfn)?.prev)
}

/// `slab->slab_list.prev` — the `mapping` union slot @24 (§7.3).
pub fn list_prev(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<u64, SlabError> {
    gate(model, base_pfn)?;
    Ok(head(model, base_pfn)?.mapping)
}

/// The `slab_list.next` write (`__list_add`/`list_del` legs).
pub fn set_list_next(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    link: u64,
) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    head_mut(model, base_pfn)?.prev = link;
    Ok(())
}

/// The `slab_list.prev` write.
pub fn set_list_prev(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    link: u64,
) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    head_mut(model, base_pfn)?.mapping = link;
    Ok(())
}

/// Resolve a stored `slab_list` link value into the next member:
/// [`PARTIAL_NULL`] → `None` (the chain end / the head sentinel);
/// the `list_del` poison pair → [`SlabError::ListCorrupt`] (the
/// `__list_del_entry_valid` family); a pfn with no memmap record →
/// `PfnUnbacked` (the `pfn_valid` catcher); a record without
/// `PGTY_slab` → `SlabNotFound` (the `page_slab()` cast gate on the
/// link).
pub fn resolve_list_link(model: &BuddyObjModel<'_>, link: u64) -> Result<Option<u64>, SlabError> {
    if link == PARTIAL_NULL {
        return Ok(None);
    }
    if link == buddy::LIST_POISON1 || link == buddy::LIST_POISON2 {
        return Err(SlabError::ListCorrupt(link));
    }
    if model.memmap.page(link).is_none() {
        return Err(SlabError::PfnUnbacked(link));
    }
    gate(model, link)?;
    Ok(Some(link))
}

/// `slab_set_node_partial` / `slab_clear_node_partial`
/// (slub.c:3582-3594 — the FLAG leg; the chain leg is B4b).
pub fn set_on_partial(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    on: bool,
) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    let e = head_mut(model, base_pfn)?;
    if on {
        e.flags |= SL_PARTIAL;
    } else {
        e.flags &= !SL_PARTIAL;
    }
    Ok(())
}

/// `slab_test_pfmemalloc` (slub.c:637-640).
pub fn pfmemalloc(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<bool, SlabError> {
    gate(model, base_pfn)?;
    Ok(head(model, base_pfn)?.flags & SL_PFMEMALLOC != 0)
}

/// `slab_set_pfmemalloc` (`alloc_slab_page`, slub.c:3361-3362 — the
/// page's pfmemalloc bit is set by the buddy's ALLOC_NO_WATERMARKS
/// leg (dead in the slice), so the model sets the slab flag through
/// this accessor when the caller reports pfmemalloc).
pub fn set_pfmemalloc(model: &mut BuddyObjModel<'_>, base_pfn: u64) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    head_mut(model, base_pfn)?.flags |= SL_PFMEMALLOC;
    Ok(())
}

/// `__slab_clear_pfmemalloc` (`__free_slab`, slub.c:3528).
pub fn clear_pfmemalloc(model: &mut BuddyObjModel<'_>, base_pfn: u64) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    head_mut(model, base_pfn)?.flags &= !SL_PFMEMALLOC;
    Ok(())
}

/// The freepointer slot address of object `obj`
/// (`object + s->offset` arithmetic, slub.c:569-577). Fail-loud on
/// a bad object or a slot outside the slab's page block.
fn freepointer_addr(
    model: &BuddyObjModel<'_>,
    base_pfn: u64,
    stride: u32,
    offset: u32,
    obj: u32,
) -> Result<u64, SlabError> {
    let objs = objects(model, base_pfn)?;
    if obj >= objs || obj as usize >= MAX_OBJS_PER_SLAB {
        return Err(SlabError::ObjectIndexOutOfRange(obj));
    }
    let addr = object_address(base_pfn, stride, obj)
        .checked_add(offset as u64)
        .ok_or(SlabError::BackingOutOfRange(
            object_address(base_pfn, stride, obj),
            8,
        ))?;
    let block_start = object_address(base_pfn, stride, 0);
    if addr + 8 - block_start > backing_len(model, base_pfn)? {
        return Err(SlabError::BackingOutOfRange(addr, 8));
    }
    Ok(addr)
}

/// `set_freepointer(s, object, fp)` (slub.c:569-577) — write the
/// next object's address (0 = NULL) at `object + s->offset` in the
/// page window (the same byte the address-keyed accessors reach —
/// the internal-memory-path identity, M-B.22).
pub fn set_freepointer(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    stride: u32,
    offset: u32,
    obj: u32,
    next_idx: i32,
) -> Result<(), SlabError> {
    let addr = freepointer_addr(model, base_pfn, stride, offset, obj)?;
    let value: u64 = if next_idx < 0 {
        0
    } else {
        if next_idx as u32 >= objects(model, base_pfn)? {
            return Err(SlabError::ObjectIndexOutOfRange(next_idx as u32));
        }
        object_address(base_pfn, stride, next_idx as u32)
    };
    let window = &mut model.page_data;
    window
        .write_bytes(addr, &value.to_le_bytes())
        .ok_or(SlabError::BackingOutOfRange(addr, 8))
}

/// `get_freepointer(s, object)` (slub.c:558-566 — the identity
/// decode; FREELIST_HARDENED off): read the stored address and
/// convert back to an object index (0 = NULL → -1).
pub fn get_freepointer(
    model: &BuddyObjModel<'_>,
    base_pfn: u64,
    stride: u32,
    offset: u32,
    obj: u32,
) -> Result<i32, SlabError> {
    let addr = freepointer_addr(model, base_pfn, stride, offset, obj)?;
    let mut buf = [0u8; 8];
    let window = &model.page_data;
    window
        .read_bytes(addr, &mut buf)
        .ok_or(SlabError::BackingOutOfRange(addr, 8))?;
    let value = u64::from_le_bytes(buf);
    if value == 0 {
        return Ok(-1);
    }
    let next = object_index(base_pfn, stride, value)?;
    if next >= objects(model, base_pfn)? {
        return Err(SlabError::ObjectIndexOutOfRange(next));
    }
    Ok(next as i32)
}

/// The live bytes of object `obj` (its whole stride) — the
/// `setup_object` in-place window (slub.c:2802, :3495).
pub fn object_bytes_mut<'w>(
    window: &'w mut PageData<'_>,
    base_pfn: u64,
    stride: u32,
    obj: u32,
    block_len: u64,
) -> Result<&'w mut [u8], SlabError> {
    let off = obj as usize * stride as usize;
    let len = stride as usize;
    let addr = object_address(base_pfn, stride, 0) + off as u64;
    if off + len > block_len as usize {
        return Err(SlabError::BackingOutOfRange(addr, len));
    }
    window
        .bytes_mut(addr, len)
        .ok_or(SlabError::BackingOutOfRange(addr, len))
}

/// Write `data` into the page window at kernel address `addr` (the
/// consumer's `slab_address`-based dereference, slub.c:3495).
/// Fail-loud and atomic: a range outside the owning slab's page
/// block or the window changes nothing.
pub fn write_bytes(model: &mut BuddyObjModel<'_>, addr: u64, data: &[u8]) -> Result<(), SlabError> {
    let base_pfn = page_slab_of_addr(model, addr)?;
    let block_start = base_pfn << PAGE_SHIFT;
    let base_off = addr - block_start;
    let end = base_off
        .checked_add(data.len() as u64)
        .ok_or(SlabError::BackingOutOfRange(addr, data.len()))?;
    if end > backing_len(model, base_pfn)? {
        return Err(SlabError::BackingOutOfRange(addr, data.len()));
    }
    let window = &mut model.page_data;
    window
        .write_bytes(addr, data)
        .ok_or(SlabError::BackingOutOfRange(addr, data.len()))
}

/// Read `buf.len()` bytes at kernel address `addr` into `buf`
/// (fail-loud, atomic).
pub fn read_into(model: &BuddyObjModel<'_>, addr: u64, buf: &mut [u8]) -> Result<(), SlabError> {
    let base_pfn = page_slab_of_addr(model, addr)?;
    let block_start = base_pfn << PAGE_SHIFT;
    let base_off = addr - block_start;
    let end = base_off
        .checked_add(buf.len() as u64)
        .ok_or(SlabError::BackingOutOfRange(addr, buf.len()))?;
    if end > backing_len(model, base_pfn)? {
        return Err(SlabError::BackingOutOfRange(addr, buf.len()));
    }
    let window = &model.page_data;
    window
        .read_bytes(addr, buf)
        .ok_or(SlabError::BackingOutOfRange(addr, buf.len()))
}

/// Whether `addr` lies inside a live slab's page block (the
/// kfree-backoff gate).
pub fn is_backed(model: &BuddyObjModel<'_>, addr: u64) -> bool {
    page_slab_of_addr(model, addr).is_ok()
}

/// The `allocate_slab` record initialization (slub.c:3482-3491 —
/// `counters = 0` then `objects = oo_objects(oo)` then
/// `slab_cache = s` — a single write here of the packed counters
/// word and the cache slot, plus the `__SetPageSlab` tag): the head
/// record becomes the live slab. The geometry checks are the pin's
/// construction-time invariants (`oo_objects` bound by
/// `calculate_sizes` against `objects:15` + `MAX_OBJS_PER_SLAB` —
/// the slice's re-verification, M-B.13f; the freepointer placement
/// `offset + 8 <= stride`, slub.c:558-577). The window zero-fill is
/// the model's determinism convention (B2 §4 — upstream pages are
/// unspecified); it runs BEFORE the record goes live so no fallible
/// step follows the tag.
#[allow(clippy::too_many_arguments)]
pub fn init_slab(
    model: &mut BuddyObjModel<'_>,
    base_pfn: u64,
    cache_id: u32,
    order: u32,
    objects: u32,
    stride: u32,
    offset: u32,
) -> Result<(), SlabError> {
    if objects as usize > MAX_OBJS_PER_SLAB {
        return Err(SlabError::ObjectsOverflow(objects));
    }
    if stride == 0 || !offset.is_multiple_of(8) || offset as u64 + 8 > stride as u64 {
        return Err(SlabError::FreepointerOutsideObject(offset, stride));
    }
    let bytes = (PAGE_SIZE as u64) << order;
    let needed = (objects as u64).checked_mul(stride as u64);
    if needed.is_none() || needed.unwrap() > bytes {
        return Err(SlabError::BackingGeometryOverflow(order, objects, stride));
    }
    // The membership predicate IS the duplicate check (a pfn already
    // PGTY_slab is a double claim — the model's fail-loud).
    let existing = model
        .memmap
        .page(base_pfn)
        .ok_or(SlabError::PfnUnbacked(base_pfn))?;
    if existing.page_type == PGTY_SLAB {
        return Err(SlabError::DuplicatePfn(base_pfn));
    }
    let start_addr = base_pfn << PAGE_SHIFT;
    {
        let window = &mut model.page_data;
        if !window.covers(start_addr, bytes as usize) {
            return Err(SlabError::BackingOutOfRange(start_addr, bytes as usize));
        }
        window
            .fill_bytes(start_addr, bytes as usize, 0)
            .expect("window coverage (preflighted above)");
    }
    // (B4a record leg appended by the migration; the PG_head/order
    // compound marks were written by the buddy alloc — this function
    // only carries the SLUB-owned fields and the tag.)
    let e = model
        .memmap
        .page_mut(base_pfn)
        .ok_or(SlabError::PfnUnbacked(base_pfn))?;
    e.next = (cache_id as u64) << 1;
    e.index = -1i64 as u64;
    e.private = pack_counters(0, objects, false);
    e.page_type = PGTY_SLAB;
    Ok(())
}

/// The teardown (`__free_slab`, slub.c:3528-3530 — `SL_pfmemalloc`
/// clear + `page->mapping = NULL`; `__ClearPageSlab` and the record
/// reset are the buddy FREE path's legs: the `page_has_type` reset
/// (page_alloc.c:1418-1421, model objfree `free_pages_prepare`)
/// drops the PGTY_slab tag and the flags sanitization clears
/// SL_partial/SL_pfmemalloc — NO tombstone here).
pub fn free_record(model: &mut BuddyObjModel<'_>, base_pfn: u64) -> Result<(), SlabError> {
    gate(model, base_pfn)?;
    let e = head_mut(model, base_pfn)?;
    e.flags &= !SL_PFMEMALLOC;
    e.mapping = 0;
    Ok(())
}

/// The memmap enumeration for the dump/inspection fixtures (the
/// `for_each_slab` counterpart's observable SET — the C dump walks
/// the per-cache lists; the set is the same, and the L-section is
/// emitted base_pfn ASCENDING, so the walk order matches). NEVER
/// called from the payload (the dump is a host fixture); no
/// allocation (the slub crate is heapless) — the callback receives
/// the pfns in ascending order.
pub fn for_each_slab(model: &BuddyObjModel<'_>, f: &mut impl FnMut(u64)) {
    let table = &model.memmap.table;
    let mut pnum = table.next_present(0);
    while let Some(p) = pnum {
        let base = p << buddy::PFN_SECTION_SHIFT;
        for i in 0..buddy::PAGES_PER_SECTION {
            if let Some(pg) = model.memmap.page(base + i) {
                if pg.page_type == PGTY_SLAB {
                    f(base + i);
                }
            }
        }
        pnum = table.next_present(p + 1);
    }
}
