//! `find_next_res` / `walk_res_desc` family (kernel/resource.c:326-560):
//! the pre-order subtree traversal (`for_each_resource` /
//! `next_resource`), the lowest-overlap search, and the
//! `walk_*_res` wrappers. Allocation-free: the reverse walk
//! collects into a fixed-capacity stack array.

use crate::{
    ResourceTree, Rid, IORES_DESC_NONE, IORESOURCE_BUSY, IORESOURCE_MEM, IORESOURCE_SYSTEM_RAM,
};

/// `is_type_match()` (resource.c:326-329): flags are a
/// superset test; `desc == IORES_DESC_NONE` skips the desc
/// test.
pub const fn is_type_match(flags: u64, desc: u64, p_flags: u64, p_desc: u64) -> bool {
    (p_flags & flags) == flags && (desc == IORES_DESC_NONE || desc == p_desc)
}

/// The `find_next_res` result: the part of the matched
/// resource inside `[start, end]` (resource.c:393-400).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoundRes {
    pub start: u64,
    pub end: u64,
    pub flags: u64,
    pub desc: u64,
    pub parent: Rid,
}

/// Why `find_next_res` refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindErr {
    /// `-EINVAL` (resource.c:354-358): `res == NULL` or
    /// `start >= end`.
    Invalid,
    /// `-ENODEV` (resource.c:401): no matching resource.
    NotFound,
}

/// `PAGE_SHIFT` for the pinned x86-64 baseline (12). The
/// PFN legs of `walk_system_ram_range` key on it.
pub const PAGE_SHIFT: u32 = 12;

/// `walk_system_ram_range()` (resource.c:560-583): PFN-based
/// SYSTEM_RAM walk. Returns the last callback value, or
/// `-EINVAL` when no callback fires (including the empty
/// `nr_pages == 0` window).
pub fn walk_system_ram_range(
    tree: &ResourceTree,
    start_pfn: u64,
    nr_pages: u64,
    mut func: impl FnMut(u64, u64) -> i32,
) -> i32 {
    let mut start = start_pfn << PAGE_SHIFT;
    let end = (start_pfn.wrapping_add(nr_pages) << PAGE_SHIFT).wrapping_sub(1);
    let flags = IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY;
    let mut ret = -22i32; // -EINVAL
    while start < end {
        let Ok(res) = tree.find_next_res(tree.iomem_root, start, end, flags, IORES_DESC_NONE)
        else {
            break;
        };
        let pfn = res.start.wrapping_add((1u64 << PAGE_SHIFT) - 1) >> PAGE_SHIFT; // PFN_UP
        let end_pfn = res.end.wrapping_add(1) >> PAGE_SHIFT; // PFN_DOWN(res.end + 1)
        if end_pfn > pfn {
            ret = func(pfn, end_pfn - pfn);
        }
        if ret != 0 {
            break;
        }
        start = res.end.wrapping_add(1);
    }
    ret
}

/// `page_is_ram()` (resource.c:590-598): true when the single
/// PFN lies in a SYSTEM_RAM range.
pub fn page_is_ram(tree: &ResourceTree, pfn: u64) -> bool {
    walk_system_ram_range(tree, pfn, 1, |_, _| 1) == 1
}

/// Capacity for `walk_system_ram_res_rev`'s collect buffer
/// (the fixture's iomem tree has a handful of SYSTEM_RAM
/// ranges; overflow is a loud refusal, never a silent drop).
pub const WALK_REV_CAP: usize = 64;

impl ResourceTree {
    /// `next_resource()` (resource.c:67-78).
    pub fn next_resource(&self, p: Rid, skip_children: bool, subtree_root: Rid) -> Option<Rid> {
        let mut cur = p;
        if !skip_children {
            let c = self.child(cur);
            if c != crate::NIL {
                return Some(c);
            }
        }
        loop {
            let sib = self.sibling(cur);
            if sib != crate::NIL {
                return Some(sib);
            }
            let parent = self.parent(cur);
            if parent == crate::NIL {
                return None;
            }
            cur = parent;
            if cur == subtree_root {
                return None;
            }
        }
    }

    /// `find_next_res()` (resource.c:348-402): the lowest
    /// resource (pre-order, children skipped until the first
    /// top-level range overlaps `[start, end]`) covering part
    /// of `[start, end]` whose flags/desc match.
    pub fn find_next_res(
        &self,
        parent: Rid,
        start: u64,
        end: u64,
        flags: u64,
        desc: u64,
    ) -> Result<FoundRes, FindErr> {
        if start >= end {
            return Err(FindErr::Invalid);
        }
        let mut skip_children = true;
        let mut p = self.child(parent);
        while p != crate::NIL {
            let rec = self.slot(p).ok_or(FindErr::NotFound)?;
            if rec.start > end {
                return Err(FindErr::NotFound); // :368-371
            }
            if rec.end < start {
                p = self.next_resource(p, skip_children, parent).unwrap_or(crate::NIL);
                continue;
            }
            skip_children = false;
            if is_type_match(flags, desc, rec.flags, rec.desc) {
                return Ok(FoundRes {
                    start: start.max(rec.start),
                    end: end.min(rec.end),
                    flags: rec.flags,
                    desc: rec.desc,
                    parent: rec.parent,
                });
            }
            p = self.next_resource(p, skip_children, parent).unwrap_or(crate::NIL);
        }
        Err(FindErr::NotFound)
    }

    /// `walk_res_desc()` (resource.c:405-423): repeatedly
    /// `find_next_res` from the previous match's end + 1,
    /// invoking `func` until it returns nonzero (that value
    /// is returned) or the range is exhausted (-EINVAL).
    pub fn walk_res_desc(
        &self,
        parent: Rid,
        mut start: u64,
        end: u64,
        flags: u64,
        desc: u64,
        mut func: impl FnMut(&FoundRes) -> i32,
    ) -> i32 {
        let mut ret = -22i32; // -EINVAL
        while start < end {
            let Ok(res) = self.find_next_res(parent, start, end, flags, desc) else {
                break;
            };
            ret = func(&res);
            if ret != 0 {
                break;
            }
            start = res.end.wrapping_add(1);
        }
        ret
    }

    /// `walk_iomem_res_desc()` (resource.c:455-459) over the
    /// `iomem_root` tree.
    pub fn walk_iomem_res_desc(
        &self,
        desc: u64,
        flags: u64,
        start: u64,
        end: u64,
        mut func: impl FnMut(&FoundRes) -> i32,
    ) -> i32 {
        self.walk_res_desc(self.iomem_root, start, end, flags, desc, &mut func)
    }

    /// `walk_system_ram_res()` (resource.c:481-488):
    /// `IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY`.
    pub fn walk_system_ram_res(
        &self,
        start: u64,
        end: u64,
        mut func: impl FnMut(&FoundRes) -> i32,
    ) -> i32 {
        self.walk_iomem_res_desc(
            IORES_DESC_NONE,
            IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY,
            start,
            end,
            &mut func,
        )
    }

    /// `walk_mem_res()` (resource.c:546-553):
    /// `IORESOURCE_MEM | IORESOURCE_BUSY`.
    pub fn walk_mem_res(
        &self,
        start: u64,
        end: u64,
        mut func: impl FnMut(&FoundRes) -> i32,
    ) -> i32 {
        self.walk_iomem_res_desc(IORES_DESC_NONE, IORESOURCE_MEM | IORESOURCE_BUSY, start, end, &mut func)
    }

    /// `walk_soft_reserve_res()` (resource.c:466-474):
    /// `IORESOURCE_BUSY` + `IORES_DESC_SOFT_RESERVED`.
    pub fn walk_soft_reserve_res(
        &self,
        start: u64,
        end: u64,
        mut func: impl FnMut(&FoundRes) -> i32,
    ) -> i32 {
        self.walk_iomem_res_desc(
            crate::IORES_DESC_SOFT_RESERVED,
            IORESOURCE_BUSY,
            start,
            end,
            &mut func,
        )
    }

    /// `walk_system_ram_res_rev()` (resource.c:496-535):
    /// collect the SYSTEM_RAM matches, then replay from
    /// highest to lowest. Overflow of the collect buffer
    /// returns -ENOMEM (the C `kvrealloc` failure leg).
    pub fn walk_system_ram_res_rev(
        &self,
        mut start: u64,
        end: u64,
        mut func: impl FnMut(&FoundRes) -> i32,
    ) -> i32 {
        let mut rams: [Option<FoundRes>; WALK_REV_CAP] = [None; WALK_REV_CAP];
        let mut n = 0usize;
        let flags = IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY;
        while start < end {
            let Ok(res) = self.find_next_res(self.iomem_root, start, end, flags, IORES_DESC_NONE)
            else {
                break;
            };
            if n >= WALK_REV_CAP {
                return -12; // -ENOMEM
            }
            rams[n] = Some(res);
            n += 1;
            start = res.end.wrapping_add(1);
        }
        let mut ret = -1i32;
        let mut i = n;
        while i > 0 {
            i -= 1;
            ret = func(&rams[i].expect("collected"));
            if ret != 0 {
                break;
            }
        }
        ret
    }
}
