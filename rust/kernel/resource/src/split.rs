//! `__reserve_region_with_split` / `reserve_region_with_split`
//! (kernel/resource.c:1149-1215): reserve `[start, end]` under
//! `root`, splitting around conflicts instead of failing.

use crate::{resource_type, ResourceTree, Rid, IORES_DESC_NONE, IORESOURCE_BUSY, NIL};

impl ResourceTree {
    /// `__reserve_region_with_split()` (resource.c:1149-1200).
    /// Returns the number of regions inserted (the C function
    /// is void; the count is observable state for tests).
    pub fn __reserve_region_with_split(
        &mut self,
        root: Rid,
        start: u64,
        end: u64,
        name: &[u8],
    ) -> usize {
        let mut inserted = 0usize;
        let mut res = self.alloc_resource();
        if res == NIL {
            return 0;
        }
        let flags = resource_type(self.slots[root as usize].flags) | IORESOURCE_BUSY;
        self.set_name(res, name);
        self.slots[res as usize].start = start;
        self.slots[res as usize].end = end;
        self.slots[res as usize].flags = flags;
        self.slots[res as usize].desc = IORES_DESC_NONE;
        let mut next_res: Rid = NIL;
        loop {
            let conflict = self.__request_resource(root, res);
            if conflict == NIL {
                inserted += 1;
                if next_res == NIL {
                    break;
                }
                res = next_res;
                next_res = NIL;
                continue;
            }
            let (cs, ce) = {
                let c = &self.slots[conflict as usize];
                (c.start, c.end)
            };
            let (rs, re) = {
                let r = &self.slots[res as usize];
                (r.start, r.end)
            };
            // conflict covered whole area
            if cs <= rs && ce >= re {
                self.free_resource(res);
                // WARN_ON(next_res) — modelled as a drop.
                if next_res != NIL {
                    self.free_resource(next_res);
                }
                break;
            }
            // failed, split and try again
            if cs > rs {
                let orig_end = re;
                self.slots[res as usize].end = cs.wrapping_sub(1);
                if ce < orig_end {
                    let nr = self.alloc_resource();
                    if nr == NIL {
                        self.free_resource(res);
                        break;
                    }
                    self.set_name(nr, name);
                    self.slots[nr as usize].start = ce.wrapping_add(1);
                    self.slots[nr as usize].end = orig_end;
                    self.slots[nr as usize].flags = flags;
                    self.slots[nr as usize].desc = IORES_DESC_NONE;
                    next_res = nr;
                }
            } else {
                self.slots[res as usize].start = ce.wrapping_add(1);
            }
        }
        inserted
    }

    /// `reserve_region_with_split()` (resource.c:1203-1215):
    /// clamp an out-of-root request to the root's range (the
    /// C `pr_err` + `dump_stack` leg is recorded as the
    /// [`ReserveFix`] outcome) and reserve; a request fully
    /// outside the root aborts without reserving.
    pub fn reserve_region_with_split(
        &mut self,
        root: Rid,
        start: u64,
        end: u64,
        name: &[u8],
    ) -> ReserveFix {
        let (rs, re) = {
            let r = &self.slots[root as usize];
            (r.start, r.end)
        };
        let mut start = start;
        let mut end = end;
        let mut fix = ReserveFix::Reserved;
        if rs > start || re < end {
            fix = ReserveFix::Clamped;
            if start > re || end < rs {
                return ReserveFix::Aborted;
            }
            if end > re {
                end = re;
            }
            if start < rs {
                start = rs;
            }
        }
        let n = self.__reserve_region_with_split(root, start, end, name);
        if fix == ReserveFix::Clamped {
            ReserveFix::Clamped
        } else if n == 0 {
            ReserveFix::ReservedNothing
        } else {
            ReserveFix::Reserved
        }
    }
}

/// Outcome of `reserve_region_with_split`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReserveFix {
    /// In-root request, regions inserted.
    Reserved,
    /// In-root request, but every piece was already covered
    /// (conflict-covered legs freed the candidates).
    ReservedNothing,
    /// Out-of-root request clamped to the root range, then
    /// reserved.
    Clamped,
    /// Fully outside the root: aborted, nothing reserved.
    Aborted,
}
