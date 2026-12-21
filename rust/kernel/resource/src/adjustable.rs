//! `release_mem_region_adjustable` (kernel/resource.c:1491-1590,
//! CONFIG_MEMORY_HOTREMOVE): release a subrange of a busy MEM
//! resource, adjusting or splitting the entry as needed.

use crate::{ResourceTree, Rid, IORESOURCE_BUSY, IORESOURCE_MEM, NIL};

/// Outcome of `release_mem_region_adjustable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseAdjust {
    /// `start`/`end` outside `iomem_resource` (WARN_ON_ONCE).
    OutOfRoot,
    /// The whole entry matched and was freed.
    FreedWhole,
    /// The entry was trimmed from the front (`end + 1..`).
    AdjustedStart,
    /// The entry was trimmed from the back (`..start - 1`).
    AdjustedEnd,
    /// The entry was split into two.
    Split,
    /// No containing busy MEM entry was found.
    NotFound,
    /// A non-MEM entry blocked the walk (C `break`).
    BlockedNonMem,
    /// A busy-flag failure (`__adjust_resource` -EBUSY) hit
    /// the WARN_ON_ONCE leg.
    AdjustFailed,
    /// Allocation of the split resource failed even on the
    /// NOFAIL retry (capacity model; C would never fail).
    AllocFailed,
}

impl ResourceTree {
    /// `append_child_to_parent()` (resource.c:1449-1461):
    /// append `child` to `parent`'s child chain.
    fn append_child_to_parent(&mut self, parent: Rid, child: Rid) {
        let mut p = self.child(parent);
        if p == NIL {
            self.slots[parent as usize].child = child;
        } else {
            while self.sibling(p) != NIL {
                p = self.sibling(p);
            }
            self.slots[p as usize].sibling = child;
        }
        self.slots[child as usize].parent = parent;
        self.slots[child as usize].sibling = NIL;
    }

    /// `reparent_children_after_split()` (resource.c:1467-1483):
    /// move children starting past `split_addr` from `low`
    /// to `high`.
    fn reparent_children_after_split(&mut self, low: Rid, high: Rid, split_addr: u64) {
        let mut link: Option<Rid> = None; // None = low.child slot
        loop {
            let child = match link {
                None => self.child(low),
                Some(prev) => self.sibling(prev),
            };
            if child == NIL {
                break;
            }
            let next = self.sibling(child);
            if self.slots[child as usize].start > split_addr {
                // unlink child
                match link {
                    None => self.slots[low as usize].child = next,
                    Some(prev) => self.slots[prev as usize].sibling = next,
                }
                self.append_child_to_parent(high, child);
            } else {
                link = Some(child);
            }
        }
    }

    /// `release_mem_region_adjustable()` (resource.c:1491-1590).
    pub fn release_mem_region_adjustable(&mut self, start: u64, size: u64) -> ReleaseAdjust {
        let parent = self.iomem_root;
        let end = start.wrapping_add(size).wrapping_sub(1);
        let (ps, pe) = {
            let r = &self.slots[parent as usize];
            (r.start, r.end)
        };
        if start < ps || end > pe {
            return ReleaseAdjust::OutOfRoot;
        }
        // Allocation retry: first pass GFP_KERNEL, then
        // __GFP_NOFAIL (capacity model: a second NIL is a
        // loud AllocFailed, never a silent loop).
        let mut new_res = self.alloc_resource();
        if new_res == NIL {
            new_res = self.alloc_resource();
            if new_res == NIL {
                return ReleaseAdjust::AllocFailed;
            }
        }
        // `p = &parent->child` walk with a holder link.
        let mut holder: Rid = NIL;
        let mut res = self.child(parent);
        let outcome;
        loop {
            if res == NIL {
                outcome = ReleaseAdjust::NotFound;
                break;
            }
            let (rs, re) = {
                let r = &self.slots[res as usize];
                (r.start, r.end)
            };
            if rs >= end {
                outcome = ReleaseAdjust::NotFound;
                break;
            }
            if rs > start || re < end {
                holder = res;
                res = self.sibling(res);
                continue;
            }
            let flags = self.slots[res as usize].flags;
            if flags & IORESOURCE_MEM == 0 {
                outcome = ReleaseAdjust::BlockedNonMem;
                break;
            }
            if flags & IORESOURCE_BUSY == 0 {
                // descend into children
                holder = NIL;
                res = self.child(res);
                continue;
            }
            // found the target resource
            if rs == start && re == end {
                // free the whole entry
                let sib = self.sibling(res);
                if holder == NIL {
                    self.slots[parent as usize].child = sib;
                } else {
                    self.slots[holder as usize].sibling = sib;
                }
                self.free_resource(res);
                outcome = ReleaseAdjust::FreedWhole;
            } else if rs == start {
                // adjust the start
                if self.__adjust_resource(res, end.wrapping_add(1), re.wrapping_sub(end)) != 0 {
                    outcome = ReleaseAdjust::AdjustFailed;
                } else {
                    outcome = ReleaseAdjust::AdjustedStart;
                }
            } else if re == end {
                // adjust the end
                if self.__adjust_resource(res, rs, start.wrapping_sub(rs)) != 0 {
                    outcome = ReleaseAdjust::AdjustFailed;
                } else {
                    outcome = ReleaseAdjust::AdjustedEnd;
                }
            } else {
                // split into two entries
                if new_res == NIL {
                    new_res = self.alloc_resource();
                    if new_res == NIL {
                        outcome = ReleaseAdjust::AllocFailed;
                        break;
                    }
                }
                let (rname, rdesc, rparent, rsib) = {
                    let r = &self.slots[res as usize];
                    (
                        r.name,
                        r.desc,
                        r.parent,
                        r.sibling,
                    )
                };
                self.set_name(new_res, &rname[..self.slots[res as usize].name_len as usize]);
                self.slots[new_res as usize].start = end.wrapping_add(1);
                self.slots[new_res as usize].end = re;
                self.slots[new_res as usize].flags = flags;
                self.slots[new_res as usize].desc = rdesc;
                self.slots[new_res as usize].parent = rparent;
                self.slots[new_res as usize].sibling = rsib;
                self.slots[new_res as usize].child = NIL;
                self.reparent_children_after_split(res, new_res, end);
                if self.__adjust_resource(res, rs, start.wrapping_sub(rs)) != 0 {
                    // C breaks; new_res stays unlinked and
                    // is freed below.
                    outcome = ReleaseAdjust::AdjustFailed;
                    break;
                }
                self.slots[res as usize].sibling = new_res;
                new_res = NIL;
                outcome = ReleaseAdjust::Split;
            }
            break;
        }
        if new_res != NIL {
            self.free_resource(new_res);
        }
        outcome
    }
}
