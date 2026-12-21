// SPDX-License-Identifier: GPL-2.0-only
//! F.9a — the I/O resource tree (`kernel/resource.c` core + the
//! `include/linux/ioport.h` representation, pinned v7.3.9; all cites
//! line-verified 2026-12-19).
//!
//! This is the REAL resource tree: `__request_resource` (:189-215,
//! out-of-root guards + sorted child-list insert + conflict return),
//! `__release_resource` (:217-245, splice vs child re-home),
//! `__release_child_resources` (:246-267, recursive unlink +
//! size-preserving range reset), `__insert_resource` (:925-970, the
//! containment-descent loop, exact-match break, "Partial overlap?
//! Bad, and unfixable" leg, child re-parenting),
//! `__request_region_locked` (:1315-1364, busy-marker derivation from
//! the parent's type bits + descend-past-non-busy leg) and
//! `__release_region` (:1409-1447, exact-busy-match unlink).
//! `include/linux/ioport.h`: `struct resource` (:20-27), the
//! `IORESOURCE_*` constants (:37-75) and `enum io_resource_descriptor`
//! (:136-147), `resource_size`/`resource_type`/`resource_ext_type`
//! (:297-308).
//!
//! # Representation deviations (recorded)
//!
//! * Slot table + `Rid` indices for `struct resource *` (the kobject
//!   precedent); upstream embeds statics (`iomem_resource`,
//!   `ioport_resource`) and `kzalloc`s request regions — here every
//!   resource is a slot (`alloc_resource`/`free_resource` ≙
//!   `alloc_resource`/`free_resource` :173-186, the slab/PageSlab
//!   discrimination is the slot table's `used` bit).
//! * `name` is a `[u8; NAME_MAX]` copy (upstream `const char *`);
//!   overflow past NAME_MAX is recorded (every boot-era name fits).
//! * The `resource_lock` read/write regions are single-CPU
//!   boot-ordered (recorded, as in kobject/lib/list).
//! * `resource_size_t` is u64 (x86_64 `unsigned long`); the C
//!   unsigned wrap of `end - start + 1` (ioport.h:299) is reproduced
//!   with `wrapping_*`.
//!
//! # Recorded absent legs (this boot era; explicit, never silent)
//!
//! * procfs `ioports`/`iomem` seq files (:160-168) and the
//!   `walk_system_ram_range`/`find_next_resource` walk family.
//! * `__adjust_resource` (:1085+), `insert_resource_expand_to_fit`
//!   (:~1020-1058, CXL-namespace), `release_mem_region_adjustable`
//!   (MEMORY_HOTREMOVE, :1500+), `__check_region`/legacy paths.
//! * The `IORESOURCE_MUXED` blocking retry of
//!   `__request_region_locked` (:1349-1355): nothing in the boot
//!   stream sets `IORESOURCE_MUXED` (drivers/mux is absent from the
//!   model); the CONDITION is still evaluated and recorded as
//!   [`EV_MUXED_WAIT`] — explicit out-of-model detection, the call
//!   then takes the `-EBUSY` failure leg honestly.
//! * `revoke_iomem` (:1240-1301): `if (!inode) return;` — the
//!   `/dev/mem` inode is established at fs_initcall level, absent in
//!   this boot era.
//! * The `%pR` printers live with the payload print layer (already
//!   implemented since the M-B.37 era); misuse/event prints are
//!   recorded as sticky event bits for the caller to render (the
//!   kobject/init-crate precedent).

#![no_std]

/// Slot handle (≙ `struct resource *`).
pub type Rid = u32;
/// ≙ NULL.
pub const NIL: Rid = u32::MAX;

/// Name capacity (recorded — upstream is a `const char *`).
pub const NAME_MAX: usize = 64;
/// Resource slot capacity (boot era: the two iomem/ioport roots,
/// host windows, device BARs, ECAM, driver regions; recorded).
const NSLOT: usize = 256;

// errno magnitudes (asm-generic/errno.h): EBUSY 16, EINVAL 22 —
// used negated, as upstream returns -EBUSY / -EINVAL.
const EBUSY: i32 = 16;
const EINVAL: i32 = 22;

// include/linux/ioport.h:37-75 (values pinned; "PCI devices expose
// these flags to userspace in the resource sysfs file, so don't
// move them").
pub const IORESOURCE_BITS: u64 = 0x0000_00ff;
// IORESOURCE_BITS members (ioport.h:121-125) — the PCI ROM legs.
pub const IORESOURCE_ROM_ENABLE: u64 = 1 << 0; // ioport.h:121 (same bit as PCI_ROM_ADDRESS_ENABLE)
pub const IORESOURCE_ROM_SHADOW: u64 = 1 << 1; // ioport.h:122
pub const IORESOURCE_PCI_FIXED: u64 = 1 << 4; // ioport.h:125
                                              // IORESOURCE_BITS members — the PnP IRQ subtypes (ioport.h:77-84;
                                              // the bits are type-relative: they overlay the PCI ROM bits).
pub const IORESOURCE_IRQ_HIGHEDGE: u64 = 1 << 0; // ioport.h:78
pub const IORESOURCE_IRQ_LOWEDGE: u64 = 1 << 1; // ioport.h:79
pub const IORESOURCE_IRQ_HIGHLEVEL: u64 = 1 << 2; // ioport.h:80
pub const IORESOURCE_IRQ_LOWLEVEL: u64 = 1 << 3; // ioport.h:81
pub const IORESOURCE_IRQ_SHAREABLE: u64 = 1 << 4; // ioport.h:82
pub const IORESOURCE_IRQ_OPTIONAL: u64 = 1 << 5; // ioport.h:83
pub const IORESOURCE_IRQ_WAKECAPABLE: u64 = 1 << 6; // ioport.h:84
                                                    // IORESOURCE_BITS members — the PnP memory/IO subtypes
                                                    // (ioport.h:102-118; acpi_dev_memresource_flags /
                                                    // acpi_dev_ioresource_flags write these, drivers/acpi/resource.c
                                                    // :73-163).
pub const IORESOURCE_MEM_WRITEABLE: u64 = 1 << 0; // ioport.h:103 (dup: IORESOURCE_READONLY)
pub const IORESOURCE_IO_16BIT_ADDR: u64 = 1 << 0; // ioport.h:116
pub const IORESOURCE_IO_SPARSE: u64 = 1 << 2; // ioport.h:118
pub const IORESOURCE_TYPE_BITS: u64 = 0x0000_1f00;
pub const IORESOURCE_IO: u64 = 0x0000_0100;
pub const IORESOURCE_MEM: u64 = 0x0000_0200;
pub const IORESOURCE_REG: u64 = 0x0000_0300;
pub const IORESOURCE_IRQ: u64 = 0x0000_0400;
pub const IORESOURCE_DMA: u64 = 0x0000_0800;
pub const IORESOURCE_BUS: u64 = 0x0000_1000;
pub const IORESOURCE_PREFETCH: u64 = 0x0000_2000;
pub const IORESOURCE_READONLY: u64 = 0x0000_4000;
pub const IORESOURCE_CACHEABLE: u64 = 0x0000_8000;
pub const IORESOURCE_RANGELENGTH: u64 = 0x0001_0000;
pub const IORESOURCE_SHADOWABLE: u64 = 0x0002_0000;
pub const IORESOURCE_SIZEALIGN: u64 = 0x0004_0000;
pub const IORESOURCE_STARTALIGN: u64 = 0x0008_0000;
pub const IORESOURCE_MEM_64: u64 = 0x0010_0000;
pub const IORESOURCE_WINDOW: u64 = 0x0020_0000;
pub const IORESOURCE_MUXED: u64 = 0x0040_0000;
pub const IORESOURCE_EXT_TYPE_BITS: u64 = 0x0100_0000;
pub const IORESOURCE_SYSRAM: u64 = 0x0100_0000;
pub const IORESOURCE_SYSRAM_DRIVER_MANAGED: u64 = 0x0200_0000;
pub const IORESOURCE_SYSRAM_MERGEABLE: u64 = 0x0400_0000;
pub const IORESOURCE_EXCLUSIVE: u64 = 0x0800_0000;
pub const IORESOURCE_DISABLED: u64 = 0x1000_0000;
pub const IORESOURCE_UNSET: u64 = 0x2000_0000;
pub const IORESOURCE_AUTO: u64 = 0x4000_0000;
pub const IORESOURCE_BUSY: u64 = 0x8000_0000;
pub const IORESOURCE_SYSTEM_RAM: u64 = IORESOURCE_MEM | IORESOURCE_SYSRAM;

/// `enum io_resource_descriptor` (ioport.h:136-147).
pub const IORES_DESC_NONE: u64 = 0;
pub const IORES_DESC_CRASH_KERNEL: u64 = 1;
pub const IORES_DESC_ACPI_TABLES: u64 = 2;
pub const IORES_DESC_ACPI_NV_STORAGE: u64 = 3;
pub const IORES_DESC_PERSISTENT_MEMORY: u64 = 4;
pub const IORES_DESC_PERSISTENT_MEMORY_LEGACY: u64 = 5;
pub const IORES_DESC_DEVICE_PRIVATE_MEMORY: u64 = 6;
pub const IORES_DESC_RESERVED: u64 = 7;
pub const IORES_DESC_SOFT_RESERVED: u64 = 8;
pub const IORES_DESC_CXL: u64 = 9;

pub mod adjustable;
pub mod adjust;
pub mod intersects;
pub mod merge;
pub mod seqdump;
pub mod split;
pub mod walk;

/// ≙ `resource_type(res)` (ioport.h:301-304).
#[inline]
pub const fn resource_type(flags: u64) -> u64 {
    flags & IORESOURCE_TYPE_BITS
}
/// ≙ `resource_ext_type(res)` (ioport.h:305-308).
#[inline]
pub const fn resource_ext_type(flags: u64) -> u64 {
    flags & IORESOURCE_EXT_TYPE_BITS
}

/// Sticky misuse/event bits — the caller renders the upstream prints
/// (kobject precedent); the payload gates assert `events() == 0`.
pub const EV_INSERT_DUP: u32 = 1 << 0; // __insert_resource WARN_ON(first == new) (:936)
pub const EV_RELEASE_CHILD_DBG: u32 = 1 << 1; // __release_child_resources KERN_DEBUG (:260; dynamic-debug default-off)
pub const EV_DEVPRIV_CONFLICT: u32 = 1 << 2; // iomem device-private conflict pr_warn (:1341-1343)
pub const EV_MUXED_WAIT: u32 = 1 << 3; // muxed wait + retry (:1349-1355) — out-of-model CONDITION detection
pub const EV_REGION_NOMEM: u32 = 1 << 4; // alloc_resource capacity ≙ kzalloc NULL (:1379-1382)
pub const EV_RELEASE_GONE: u32 = 1 << 5; // __release_region pr_warn "Trying to free nonexistent resource" (:1447)
pub const EV_RELEASE_NO_PARENT: u32 = 1 << 6; // release of an unlinked resource (:221 `old->parent->child` — C NULL-deref oops; modelled as -EINVAL + event)
pub const EV_EXPAND: u32 = 1 << 7; // insert_resource_expand_to_fit expansion pr_info (:1049)

/// One resource (≙ `struct resource`, ioport.h:20-27; `start`/`end`
/// are inclusive, `parent`/`sibling`/`child` ≙ the three pointers).
#[derive(Clone, Copy)]
pub struct ResourceRec {
    pub used: bool,
    pub start: u64,
    pub end: u64,
    pub name: [u8; NAME_MAX],
    pub name_len: u8,
    pub flags: u64,
    pub desc: u64,
    pub parent: Rid,
    pub sibling: Rid,
    pub child: Rid,
}

const ZERO_SLOT: ResourceRec = ResourceRec {
    used: false,
    start: 0,
    end: 0,
    name: [0; NAME_MAX],
    name_len: 0,
    flags: 0,
    desc: IORES_DESC_NONE,
    parent: NIL,
    sibling: NIL,
    child: NIL,
};

/// The resource universe for this boot era (one instance owned by
/// the consumer; upstream's global `resource_lock`-protected forest
/// hangs from roots the caller allocates, ≙ `iomem_resource` /
/// `ioport_resource`).
pub struct ResourceTree {
    pub slots: [ResourceRec; NSLOT],
    events: u32,
    /// Slot id of the `iomem_resource` counterpart (NIL until the
    /// consumer registers it) — the `parent == &iomem_resource`
    /// legs of `__request_region_locked` (:1338) key on it.
    pub iomem_root: Rid,
    /// `insert_resource_expand_to_fit` expansion count.
    expand_count: u32,
}

impl ResourceTree {
    pub const NEW: ResourceTree = ResourceTree {
        slots: [ZERO_SLOT; NSLOT],
        events: 0,
        iomem_root: NIL,
        expand_count: 0,
    };

    /// The sticky event bits (misuse legs reached since construction).
    pub fn events(&self) -> u32 {
        self.events
    }
    pub fn take_events(&mut self) -> u32 {
        let e = self.events;
        self.events = 0;
        e
    }

    pub fn slot(&self, rid: Rid) -> Option<&ResourceRec> {
        if rid < NSLOT as u32 && self.slots[rid as usize].used {
            Some(&self.slots[rid as usize])
        } else {
            None
        }
    }
    pub fn name(&self, rid: Rid) -> &[u8] {
        let s = &self.slots[rid as usize];
        &s.name[..s.name_len as usize]
    }
    pub fn parent(&self, rid: Rid) -> Rid {
        self.slots[rid as usize].parent
    }
    pub fn child(&self, rid: Rid) -> Rid {
        self.slots[rid as usize].child
    }
    pub fn sibling(&self, rid: Rid) -> Rid {
        self.slots[rid as usize].sibling
    }

    /// ≙ `resource_size()` (ioport.h:297-300) — unsigned wrap kept.
    pub fn resource_size(&self, rid: Rid) -> u64 {
        let s = &self.slots[rid as usize];
        s.end.wrapping_sub(s.start).wrapping_add(1)
    }

    /// ≙ `alloc_resource(GFP_KERNEL)` (:181-184); capacity ≙
    /// kzalloc failure (returns NIL, sets [`EV_REGION_NOMEM`]).
    pub fn alloc_resource(&mut self) -> Rid {
        for i in 0..NSLOT {
            if !self.slots[i].used {
                self.slots[i] = ResourceRec {
                    used: true,
                    ..ZERO_SLOT
                };
                return i as Rid;
            }
        }
        self.events |= EV_REGION_NOMEM;
        NIL
    }

    /// ≙ `free_resource()` (:173-179, the PageSlab/kfree leg is the
    /// slot-table `used` bit).
    pub fn free_resource(&mut self, rid: Rid) {
        if rid < NSLOT as u32 {
            self.slots[rid as usize] = ZERO_SLOT;
        }
    }

    /// A new unlinked resource with the given range/flags/name/desc
    /// (the C caller-side `struct resource` initialisation of
    /// statics and `DEFINE_RES_*` — ioport.h:150-183).
    pub fn new_resource(
        &mut self,
        start: u64,
        end: u64,
        name: &[u8],
        flags: u64,
        desc: u64,
    ) -> Rid {
        self.alloc_named(start, end, name, flags, desc)
    }

    fn alloc_named(&mut self, start: u64, end: u64, name: &[u8], flags: u64, desc: u64) -> Rid {
        let rid = self.alloc_resource();
        if rid == NIL {
            return NIL;
        }
        self.slots[rid as usize].start = start;
        self.slots[rid as usize].end = end;
        self.slots[rid as usize].flags = flags;
        self.slots[rid as usize].desc = desc;
        self.set_name(rid, name);
        rid
    }

    /// ≙ `resource_set_range()` (ioport.h) / the inline
    /// `res->start = ..; res->end = ..` field legs (probe.c
    /// `__pci_read_base` fill + fail/unset zeroing, i386.c claim
    /// zeroing). In this representation the slot IS the resource,
    /// so upstream's direct field writes are explicit setters; the
    /// F.9b-2 callers use them only on UNLINKED slots (fill before
    /// claim, zero after failed claim, ROM-flag off on
    /// unregistered resources) — never on a linked tree member
    /// outside upstream's own field-write legs.
    pub fn set_range(&mut self, rid: Rid, start: u64, end: u64) {
        let s = &mut self.slots[rid as usize];
        s.start = start;
        s.end = end;
    }

    /// ≙ the `res->flags = ..` / `res->flags &= ~..` field legs
    /// (same safety note as [`ResourceTree::set_range`]).
    pub fn set_flags(&mut self, rid: Rid, flags: u64) {
        self.slots[rid as usize].flags = flags;
    }

    /// Copy `name` into the slot (truncation beyond NAME_MAX is the
    /// recorded capacity deviation).
    pub fn set_name(&mut self, rid: Rid, name: &[u8]) {
        let n = name.len().min(NAME_MAX);
        let s = &mut self.slots[rid as usize];
        s.name = [0; NAME_MAX];
        s.name[..n].copy_from_slice(&name[..n]);
        s.name_len = n as u8;
    }

    /// ≙ `rename_region()` (`p->name = new_name` — the C leg is a
    /// plain pointer swap): the rtc_cmos claim renamed to the rtc
    /// device name (rtc-cmos.c:1064 `rename_region(ports,
    /// dev_name(&cmos_rtc.rtc->dev))`).
    pub fn rename_region(&mut self, rid: Rid, new_name: &[u8]) {
        self.set_name(rid, new_name);
    }

    /// ≙ `__request_resource()` (:189-215). Returns the conflict
    /// slot (≙ non-NULL return) or NIL on success (≙ NULL):
    /// out-of-root (three guards :194-199), a child overlapping the
    /// new range (:211-213), else linked at the sorted position
    /// (:202-209).
    pub fn __request_resource(&mut self, root: Rid, new: Rid) -> Rid {
        let (rs, re) = {
            let r = &self.slots[root as usize];
            (r.start, r.end)
        };
        let (ns, ne) = {
            let n = &self.slots[new as usize];
            (n.start, n.end)
        };
        if ne < ns || ns < rs || ne > re {
            return root;
        }
        // `p` starts at &root->child; holder==NIL means "the link is
        // root.child", else holder.sibling is the link.
        let mut holder: Rid = NIL;
        let mut tmp = self.slots[root as usize].child;
        loop {
            if tmp == NIL || self.slots[tmp as usize].start > ne {
                self.slots[new as usize].sibling = tmp;
                if holder == NIL {
                    self.slots[root as usize].child = new;
                } else {
                    self.slots[holder as usize].sibling = new;
                }
                self.slots[new as usize].parent = root;
                return NIL;
            }
            let next = self.slots[tmp as usize].sibling;
            if self.slots[tmp as usize].end < ns {
                holder = tmp;
                tmp = next;
                continue;
            }
            return tmp; // :213 `return tmp`
        }
    }

    /// ≙ `request_resource_conflict()` (:283-291) — the lock region
    /// is boot-ordered (recorded).
    pub fn request_resource_conflict(&mut self, root: Rid, new: Rid) -> Rid {
        self.__request_resource(root, new)
    }

    /// ≙ `request_resource()` (:300-307): conflict ? -EBUSY : 0.
    pub fn request_resource(&mut self, root: Rid, new: Rid) -> i32 {
        if self.request_resource_conflict(root, new) == NIL {
            0
        } else {
            -EBUSY
        }
    }

    /// ≙ `__release_resource()` (:217-245). `release_child=true`
    /// (the `release_resource` API) unlinks `old` and LEAVES its
    /// children off-tree (stale `old.child` link, as in C);
    /// `release_child=false` (the `remove_resource` API) splices the
    /// children up into `old`'s position, re-parented (:229-236).
    /// `old`'s parent link is cleared (:240). An unlinked `old`
    /// (parent NIL) is the C NULL-deref-oops leg: recorded
    /// [`EV_RELEASE_NO_PARENT`] + `-EINVAL` (the chain walk not
    /// finding `old` is the plain `-EINVAL` at :244).
    pub fn __release_resource(&mut self, old: Rid, release_child: bool) -> i32 {
        let parent = self.slots[old as usize].parent;
        if parent == NIL {
            self.events |= EV_RELEASE_NO_PARENT;
            return -EINVAL;
        }
        let mut holder: Rid = NIL; // ≙ `p` link (NIL ⇒ parent.child)
        let mut tmp = self.slots[parent as usize].child;
        loop {
            if tmp == NIL {
                return -EINVAL; // :224-225 `if (!tmp) break`
            }
            if tmp == old {
                let old_sib = self.slots[tmp as usize].sibling;
                let link;
                if release_child || self.slots[tmp as usize].child == NIL {
                    link = old_sib; // :228 `*p = tmp->sibling`
                } else {
                    // :230-235: every child re-parented to old->parent,
                    // child chain spliced in, chain tail picks up
                    // old->sibling.
                    let mut chd = self.slots[tmp as usize].child;
                    loop {
                        self.slots[chd as usize].parent = parent;
                        if self.slots[chd as usize].sibling == NIL {
                            break;
                        }
                        chd = self.slots[chd as usize].sibling;
                    }
                    link = self.slots[tmp as usize].child;
                    self.slots[chd as usize].sibling = old_sib;
                }
                if holder == NIL {
                    self.slots[parent as usize].child = link;
                } else {
                    self.slots[holder as usize].sibling = link;
                }
                self.slots[old as usize].parent = NIL;
                return 0;
            }
            holder = tmp;
            tmp = self.slots[tmp as usize].sibling;
        }
    }

    /// ≙ `release_resource()` (:314-321): `__release_resource(old, true)`.
    pub fn release_resource(&mut self, old: Rid) -> i32 {
        self.__release_resource(old, true)
    }

    /// ≙ `remove_resource()` (:1075-1083): `__release_resource(old, false)`.
    pub fn remove_resource(&mut self, old: Rid) -> i32 {
        self.__release_resource(old, false)
    }

    /// ≙ `__release_child_resources()` (:246-267): unlink the whole
    /// child chain from `r`, clear each child's parent/sibling,
    /// recurse, then reset the range to `[0, size-1]` keeping flags
    /// (":262 `/* need to restore size, and keep flags */`"). The
    /// KERN_DEBUG per-child print (:260) is [`EV_RELEASE_CHILD_DBG`]
    /// (dynamic-debug default-off; the caller renders).
    pub fn __release_child_resources(&mut self, r: Rid) {
        let mut p = self.slots[r as usize].child;
        self.slots[r as usize].child = NIL;
        while p != NIL {
            let tmp = p;
            p = self.slots[tmp as usize].sibling;
            self.slots[tmp as usize].parent = NIL;
            self.slots[tmp as usize].sibling = NIL;
            self.__release_child_resources(tmp);
            self.events |= EV_RELEASE_CHILD_DBG;
            let size = self.resource_size(tmp);
            self.slots[tmp as usize].start = 0;
            self.slots[tmp as usize].end = size.wrapping_sub(1);
        }
    }

    /// ≙ `release_child_resources()` (:269-276).
    pub fn release_child_resources(&mut self, r: Rid) {
        self.__release_child_resources(r);
    }

    /// ≙ `__insert_resource()` (:925-970). Returns the conflict slot
    /// or NIL on success. The containment-descent loop (:929-945),
    /// the "Partial overlap? Bad, and unfixable" scan (:947-954) and
    /// the re-home wiring (:956-969) are transcribed line by line.
    pub fn __insert_resource(&mut self, parent0: Rid, new: Rid) -> Rid {
        let mut parent = parent0;
        let first;
        loop {
            let f = self.__request_resource(parent, new);
            if f == NIL {
                return NIL; // :932-933
            }
            if f == parent {
                return f; // :935-936 `if (first == parent) return first`
            }
            if f == new {
                self.events |= EV_INSERT_DUP; // :937 WARN_ON duplicated insertion
                return f;
            }
            let (fs, fe) = {
                let s = &self.slots[f as usize];
                (s.start, s.end)
            };
            let (ns, ne) = {
                let n = &self.slots[new as usize];
                (n.start, n.end)
            };
            if fs > ns || fe < ne {
                first = f; // :940 break (partial containment: descend stops)
                break;
            }
            if fs == ns && fe == ne {
                first = f; // :942-943 exact-match break
                break;
            }
            parent = f; // :944 `for(;; parent = first)`
        }

        let mut next = first;
        loop {
            let (ns2, ne2) = {
                let s = &self.slots[next as usize];
                (s.start, s.end)
            };
            let (ns, ne) = {
                let n = &self.slots[new as usize];
                (n.start, n.end)
            };
            if ns2 < ns || ne2 > ne {
                return next; // :949-950 "Partial overlap? Bad, and unfixable"
            }
            let sib = self.slots[next as usize].sibling;
            if sib == NIL {
                break; // :951-952
            }
            if self.slots[sib as usize].start > ne {
                break; // :953-954
            }
            next = sib;
        }

        self.slots[new as usize].parent = parent;
        self.slots[new as usize].sibling = self.slots[next as usize].sibling; // :957
        self.slots[new as usize].child = first; // :958
        self.slots[next as usize].sibling = NIL; // :960

        // :961-962 re-home every moved child under `new`.
        let mut n = first;
        while n != NIL {
            self.slots[n as usize].parent = new;
            n = self.slots[n as usize].sibling;
        }

        // :964-969 re-link `new` into parent's child chain at `first`'s place.
        if self.slots[parent as usize].child == first {
            self.slots[parent as usize].child = new;
        } else {
            let mut n2 = self.slots[parent as usize].child;
            while self.slots[n2 as usize].sibling != first {
                n2 = self.slots[n2 as usize].sibling;
            }
            self.slots[n2 as usize].sibling = new;
        }
        NIL // :970 `return NULL`
    }

    /// ≙ `insert_resource_conflict()` (:990-998).
    pub fn insert_resource_conflict(&mut self, parent: Rid, new: Rid) -> Rid {
        self.__insert_resource(parent, new)
    }

    /// ≙ `insert_resource()` (:1010-1017): conflict ? -EBUSY : 0.
    pub fn insert_resource(&mut self, parent: Rid, new: Rid) -> i32 {
        if self.insert_resource_conflict(parent, new) == NIL {
            0
        } else {
            -EBUSY
        }
    }

    /// ≙ `__request_region_locked()` (:1315-1364): name/start/end
    /// from the caller, flags derived from the PARENT's type bits +
    /// `IORESOURCE_BUSY` + caller flags, desc inherited (:1322-1326);
    /// on conflict: the iomem device-private warn leg (:1338-1343),
    /// the descend-past-non-busy-conflict leg (:1344-1348), the
    /// muxed condition check (:1349, recorded), else -EBUSY (:1359).
    fn __request_region_locked(
        &mut self,
        res: Rid,
        mut parent: Rid,
        start: u64,
        n: u64,
        name: &[u8],
        flags: u64,
    ) -> i32 {
        self.set_name(res, name);
        self.slots[res as usize].start = start;
        self.slots[res as usize].end = start.wrapping_add(n).wrapping_sub(1); // :1321

        loop {
            let pf = self.slots[parent as usize].flags;
            self.slots[res as usize].flags =
                resource_type(pf) | resource_ext_type(pf) | IORESOURCE_BUSY | flags; // :1325-1326
            self.slots[res as usize].desc = self.slots[parent as usize].desc; // :1327

            let conflict = self.__request_resource(parent, res);
            if conflict == NIL {
                break; // :1330-1331
            }
            if parent == self.iomem_root
                && self.slots[conflict as usize].desc == IORES_DESC_DEVICE_PRIVATE_MEMORY
            {
                self.events |= EV_DEVPRIV_CONFLICT; // :1338-1343 pr_warn
            }
            // :1344-1348 `if (conflict != parent) { if (!(conflict
            // ->flags & IORESOURCE_BUSY)) { parent = conflict;
            // continue; } }` (collapsed — logically identical).
            if conflict != parent && self.slots[conflict as usize].flags & IORESOURCE_BUSY == 0 {
                parent = conflict; // descend into the window
                continue;
            }
            if self.slots[conflict as usize].flags & flags & IORESOURCE_MUXED != 0 {
                // :1349-1355 blocking add_wait_queue/schedule/retry —
                // explicitly out of model (nothing sets IORESOURCE_MUXED
                // in this stream); the CONDITION fired is recorded, then
                // the honest failure leg below.
                self.events |= EV_MUXED_WAIT;
                return -EBUSY;
            }
            return -EBUSY; // :1358 "Uhhuh, that didn't work out.."
        }
        0
    }

    /// ≙ `__request_region()` (:1375-1396): allocate, locked insert,
    /// free-on-failure, `revoke_iomem` (absent boot-era leg — the
    /// `/dev/mem` inode does not exist yet, :1264 `if (!inode)
    /// return;`). Returns the region slot or NIL (≙ NULL).
    pub fn __request_region(
        &mut self,
        parent: Rid,
        start: u64,
        n: u64,
        name: &[u8],
        flags: u64,
    ) -> Rid {
        let res = self.alloc_resource(); // :1379 (NULL on capacity → EV_REGION_NOMEM)
        if res == NIL {
            return NIL;
        }
        let ret = self.__request_region_locked(res, parent, start, n, name, flags);
        if ret != 0 {
            self.free_resource(res); // :1389-1391
            return NIL;
        }
        res
    }

    /// ≙ `__release_region()` (:1409-1447): walk `parent`'s child
    /// chain; a container covering the range but not BUSY is
    /// descended into (:1438-1440); an exact busy match is unlinked
    /// and freed (:1441-1446); otherwise the "Trying to free
    /// nonexistent resource" pr_warn leg ([`EV_RELEASE_GONE`]).
    pub fn __release_region(&mut self, parent: Rid, start: u64, n: u64) {
        // The C `struct resource **p` — here (holder, p_is_child):
        // holder==NIL && !p_is_child ⇒ the link is parent.child;
        // p_is_child ⇒ slots[holder].child (the :1438 descent);
        // else slots[holder].sibling.
        let mut holder: Rid = NIL;
        let mut p_is_child = false;
        let mut res = self.slots[parent as usize].child;
        let end = start.wrapping_add(n).wrapping_sub(1); // :1417
        loop {
            if res == NIL {
                break; // :1423-1424
            }
            let (rs, re) = {
                let s = &self.slots[res as usize];
                (s.start, s.end)
            };
            if rs <= start && re >= end {
                if self.slots[res as usize].flags & IORESOURCE_BUSY == 0 {
                    holder = res; // :1438-1439 p = &res->child
                    p_is_child = true;
                    res = self.slots[res as usize].child;
                    continue;
                }
                if rs != start || re != end {
                    break; // :1440-1441
                }
                // :1442 `*p = res->sibling`
                if holder == NIL && !p_is_child {
                    self.slots[parent as usize].child = self.slots[res as usize].sibling;
                } else if p_is_child {
                    self.slots[holder as usize].child = self.slots[res as usize].sibling;
                } else {
                    self.slots[holder as usize].sibling = self.slots[res as usize].sibling;
                }
                // :1443-1444 IORESOURCE_MUXED wake: absent (mux never set).
                self.free_resource(res); // :1445 free_resource
                return;
            }
            holder = res; // p = &res->sibling
            p_is_child = false;
            res = self.slots[res as usize].sibling;
        }
        self.events |= EV_RELEASE_GONE; // :1447 pr_warn
    }
}
