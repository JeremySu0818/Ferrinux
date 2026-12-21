//! `__adjust_resource` / `adjust_resource` /
//! `insert_resource_expand_to_fit` (kernel/resource.c:1020-1150).

use crate::{ResourceTree, Rid, EV_EXPAND};

impl ResourceTree {
    /// `__adjust_resource()` (resource.c:1086-1128): resize `res`
    /// to `[start, start + size - 1]`, refusing (-EBUSY) when the
    /// new range escapes the parent, overlaps the next sibling,
    /// overlaps the previous sibling, or any child escapes it.
    /// A parentless resource skips the parent/sibling checks.
    pub fn __adjust_resource(&mut self, res: Rid, start: u64, size: u64) -> i32 {
        let end = start.wrapping_add(size).wrapping_sub(1);
        let parent = self.parent(res);
        if parent != crate::NIL {
            let (ps, pe) = {
                let s = &self.slots[parent as usize];
                (s.start, s.end)
            };
            if start < ps || end > pe {
                return -16; // -EBUSY
            }
            let sib = self.sibling(res);
            if sib != crate::NIL && self.slots[sib as usize].start <= end {
                return -16;
            }
            let mut tmp = self.child(parent);
            if tmp != res {
                while tmp != crate::NIL && self.slots[tmp as usize].sibling != res {
                    tmp = self.slots[tmp as usize].sibling;
                }
                // C dereferences tmp unchecked: res is a child of
                // parent, so the scan always terminates at res.
                if tmp != crate::NIL && start <= self.slots[tmp as usize].end {
                    return -16;
                }
            }
        }
        let mut tmp = self.child(res);
        while tmp != crate::NIL {
            let c = &self.slots[tmp as usize];
            if c.start < start || c.end > end {
                return -16;
            }
            tmp = c.sibling;
        }
        self.slots[res as usize].start = start;
        self.slots[res as usize].end = end;
        0
    }

    /// `adjust_resource()` (resource.c:1136-1147): the locked
    /// wrapper (locks are a no-op in this single-CPU model).
    pub fn adjust_resource(&mut self, res: Rid, start: u64, size: u64) -> i32 {
        self.__adjust_resource(res, start, size)
    }

    /// `insert_resource_expand_to_fit()` (resource.c:1027-1055):
    /// insert `new` under `root`, expanding its range to cover
    /// each conflict and retrying until the insert succeeds or
    /// the conflict is `root` itself. A no-op when `new` is
    /// already linked. Each expansion is recorded as
    /// [`EV_EXPAND`] (the C `pr_info` leg; the range growth is
    /// the functional effect).
    pub fn insert_resource_expand_to_fit(&mut self, root: Rid, new: Rid) {
        if self.parent(new) != crate::NIL {
            return; // `if (new->parent) return;`
        }
        loop {
            let conflict = self.__insert_resource(root, new);
            if conflict == crate::NIL || conflict == root {
                break;
            }
            let (cs, ce) = {
                let c = &self.slots[conflict as usize];
                (c.start, c.end)
            };
            let n = &mut self.slots[new as usize];
            if cs < n.start {
                n.start = cs;
            }
            if ce > n.end {
                n.end = ce;
            }
            self.events |= EV_EXPAND;
            self.expand_count += 1;
        }
    }

    /// Number of `insert_resource_expand_to_fit` expansions
    /// performed since construction.
    pub fn expand_count(&self) -> u32 {
        self.expand_count
    }
}
