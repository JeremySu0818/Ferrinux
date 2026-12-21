//! `__region_intersects` / `region_intersects` /
//! `resource_alignment` (kernel/resource.c:600-695, 1225-1238).

use crate::{
    walk::is_type_match, ResourceTree, Rid, IORESOURCE_SIZEALIGN, IORESOURCE_STARTALIGN, NIL,
};

pub const REGION_INTERSECTS: i32 = 0;
pub const REGION_DISJOINT: i32 = 1;
pub const REGION_MIXED: i32 = 2;

/// `resource_overlaps()` (include/linux/ioport.h:334-337).
pub const fn resource_overlaps(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> bool {
    a_start <= b_end && a_end >= b_start
}

/// `resource_intersection()` (ioport.h:339-347): the overlap
/// interval, or `None` when disjoint.
pub const fn resource_intersection(
    a_start: u64,
    a_end: u64,
    b_start: u64,
    b_end: u64,
) -> Option<(u64, u64)> {
    if !resource_overlaps(a_start, a_end, b_start, b_end) {
        return None;
    }
    Some((if a_start > b_start { a_start } else { b_start },
          if a_end < b_end { a_end } else { b_end }))
}

impl ResourceTree {
    /// `__region_intersects()` (resource.c:600-661): classify
    /// `[start, start + size - 1]` against the children of
    /// `parent` — matching descendants count as `type`,
    /// uncovered intersections as `other`.
    pub fn __region_intersects(
        &self,
        parent: Rid,
        start: u64,
        size: u64,
        flags: u64,
        desc: u64,
    ) -> i32 {
        let mut typ = 0i32;
        let mut other = 0i32;
        // `res = DEFINE_RES(start, size, 0)`.
        let res_end = start.wrapping_add(size).wrapping_sub(1);
        let mut p = self.child(parent);
        while p != NIL {
            let (ps, pe) = {
                let r = &self.slots[p as usize];
                (r.start, r.end)
            };
            if let Some(mut o) = resource_intersection(ps, pe, start, res_end) {
                let r = &self.slots[p as usize];
                if is_type_match(flags, desc, r.flags, r.desc) {
                    typ += 1;
                    p = self.sibling(p);
                    continue;
                }
                let mut covered = false;
                let mut dp = self.child(p);
                while dp != NIL {
                    let (ds, de) = {
                        let r = &self.slots[dp as usize];
                        (r.start, r.end)
                    };
                    if resource_overlaps(ds, de, start, res_end) {
                        let r = &self.slots[dp as usize];
                        if is_type_match(flags, desc, r.flags, r.desc) {
                            typ += 1;
                            if ds > o.0 {
                                break;
                            }
                            if de >= o.1 {
                                covered = true;
                                break;
                            }
                            o.0 = o.0.max(de.wrapping_add(1));
                        }
                    }
                    dp = self.next_resource(dp, false, p).unwrap_or(NIL);
                }
                if !covered {
                    other += 1;
                }
            }
            p = self.sibling(p);
        }
        if typ == 0 {
            REGION_DISJOINT
        } else if other == 0 {
            REGION_INTERSECTS
        } else {
            REGION_MIXED
        }
    }

    /// `region_intersects()` (resource.c:683-693) over the
    /// `iomem_resource` tree.
    pub fn region_intersects(&self, start: u64, size: u64, flags: u64, desc: u64) -> i32 {
        self.__region_intersects(self.iomem_root, start, size, flags, desc)
    }

    /// `resource_alignment()` (resource.c:1225-1238).
    pub fn resource_alignment(&self, res: Rid) -> u64 {
        let r = &self.slots[res as usize];
        match r.flags & (IORESOURCE_SIZEALIGN | IORESOURCE_STARTALIGN) {
            IORESOURCE_SIZEALIGN => r.end.wrapping_sub(r.start).wrapping_add(1),
            IORESOURCE_STARTALIGN => r.start,
            _ => 0,
        }
    }
}
