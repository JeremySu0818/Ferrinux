//! `lookup_resource`, `merge_system_ram_resource`,
//! `iomem_map_sanity_check`, `resource_is_exclusive`
//! (kernel/resource.c:900-925, 1600-1660, 1839-1945).

use crate::walk::PAGE_SHIFT;
use crate::{
    ResourceTree, Rid, IORESOURCE_BUSY, IORESOURCE_EXCLUSIVE, IORESOURCE_SYSTEM_RAM,
    IORESOURCE_SYSRAM_MERGEABLE, NIL,
};

impl ResourceTree {
    /// `lookup_resource()` (resource.c:907-921): the child
    /// of `root` whose start matches, or `None`.
    pub fn lookup_resource(&self, root: Rid, start: u64) -> Option<Rid> {
        let mut res = self.child(root);
        while res != NIL {
            if self.slots[res as usize].start == start {
                return Some(res);
            }
            res = self.sibling(res);
        }
        None
    }

    /// `system_ram_resources_mergeable()` (resource.c:1600-1607).
    fn system_ram_resources_mergeable(&self, r1: Rid, r2: Rid) -> bool {
        let (a, b) = (&self.slots[r1 as usize], &self.slots[r2 as usize]);
        a.flags == b.flags
            && a.end.wrapping_add(1) == b.start
            && a.name == b.name
            && a.name_len == b.name_len
            && a.desc == b.desc
            && a.child == NIL
            && b.child == NIL
    }

    /// `merge_system_ram_resource()` (resource.c:1627-1660):
    /// mark `res` mergeable and merge it with the next and
    /// previous mergeable siblings. Returns the surviving
    /// Rid (or `None` when the flags gate refuses).
    pub fn merge_system_ram_resource(&mut self, res: Rid) -> Option<Rid> {
        let flags = IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY;
        if self.slots[res as usize].flags & flags != flags {
            return None; // WARN_ON_ONCE gate
        }
        self.slots[res as usize].flags |= IORESOURCE_SYSRAM_MERGEABLE;
        // Merge with next.
        let cur = self.sibling(res);
        if cur != NIL && self.system_ram_resources_mergeable(res, cur) {
            self.slots[res as usize].end = self.slots[cur as usize].end;
            self.slots[res as usize].sibling = self.sibling(cur);
            self.free_resource(cur);
        }
        // Merge with previous.
        let parent = self.parent(res);
        let mut prev = self.child(parent);
        while prev != NIL && self.sibling(prev) != res {
            prev = self.sibling(prev);
        }
        if prev != NIL && self.system_ram_resources_mergeable(prev, res) {
            self.slots[prev as usize].end = self.slots[res as usize].end;
            self.slots[prev as usize].sibling = self.sibling(res);
            self.free_resource(res);
            return Some(prev);
        }
        Some(res)
    }

    /// `iomem_map_sanity_check()` (resource.c:1839-1871):
    /// -1 when a non-BUSY resource only partially covers
    /// the PFN span of `[addr, addr + size - 1]`.
    pub fn iomem_map_sanity_check(&self, addr: u64, size: u64) -> i32 {
        let end = addr.wrapping_add(size).wrapping_sub(1);
        let mut p = self.child(self.iomem_root);
        while p != NIL {
            let rec = &self.slots[p as usize];
            if rec.start <= end && rec.end >= addr {
                if (rec.start >> PAGE_SHIFT) <= (addr >> PAGE_SHIFT)
                    && (rec.end >> PAGE_SHIFT) >= (end >> PAGE_SHIFT)
                {
                    // PFN span fully covered: continue.
                } else if rec.flags & IORESOURCE_BUSY == 0 {
                    return -1;
                }
            }
            p = self.next_resource(p, false, NIL).unwrap_or(NIL);
        }
        0
    }

    /// `resource_is_exclusive()` (resource.c:1889-1934).
    /// `strict_iomem_checks` models CONFIG_STRICT_DEVMEM
    /// and `io_strict_devmem` models CONFIG_IO_STRICT_DEVMEM.
    pub fn resource_is_exclusive(
        &self,
        root: Rid,
        addr: u64,
        size: u64,
        strict_iomem_checks: bool,
        io_strict_devmem: bool,
    ) -> bool {
        let exclusive_system_ram = IORESOURCE_SYSTEM_RAM | IORESOURCE_EXCLUSIVE;
        let mut skip_children;
        let mut p = self.child(root);
        while p != NIL {
            let rec = &self.slots[p as usize];
            if rec.start >= addr.wrapping_add(size) {
                break;
            }
            if rec.end < addr {
                skip_children = true;
                p = self.next_resource(p, skip_children, root).unwrap_or(NIL);
                continue;
            }
            skip_children = false;
            if rec.flags & exclusive_system_ram == exclusive_system_ram {
                return true;
            }
            if !strict_iomem_checks || rec.flags & IORESOURCE_BUSY == 0 {
                p = self.next_resource(p, skip_children, root).unwrap_or(NIL);
                continue;
            }
            if io_strict_devmem || rec.flags & IORESOURCE_EXCLUSIVE != 0 {
                return true;
            }
            p = self.next_resource(p, skip_children, root).unwrap_or(NIL);
        }
        false
    }

    /// `iomem_is_exclusive()` (resource.c:1936-1939).
    pub fn iomem_is_exclusive(
        &self,
        addr: u64,
        strict_iomem_checks: bool,
        io_strict_devmem: bool,
    ) -> bool {
        self.resource_is_exclusive(
            self.iomem_root,
            addr & !((1u64 << PAGE_SHIFT) - 1), // PAGE_MASK
            1u64 << PAGE_SHIFT,                  // PAGE_SIZE
            strict_iomem_checks,
            io_strict_devmem,
        )
    }
}
