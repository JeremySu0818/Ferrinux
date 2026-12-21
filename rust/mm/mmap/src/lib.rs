//! `struct vm_area_struct` / `struct mm_struct`
//! value model (include/linux/mm_types.h) and the
//! `do_mmap()` validation + `mmap_region()`
//! insertion legs (mm/mmap.c). The VMA list is a
//! sorted fixed-capacity array standing in for the
//! Maple Tree. Capacity and mutation behavior differ. Page-fault handling,
//! `f_op->mmap`, and `get_unmapped_area` arch
//! refinements are recorded absences.
//!
//! `no_std`, `forbid(unsafe_code)`.

#![no_std]
#![forbid(unsafe_code)]

pub mod slab_mm;

/// `PAGE_SHIFT` / `PAGE_SIZE` (x86-64 baseline).
pub const PAGE_SHIFT: u32 = 12;
pub const PAGE_SIZE: u64 = 1 << PAGE_SHIFT;
/// `PAGE_ALIGN()` (include/linux/mm.h): wrapping,
/// as the C unsigned arithmetic does.
pub const fn page_align(addr: u64) -> u64 {
    addr.wrapping_add(PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}

/// `PROT_*` (uapi/asm-generic/mman-common.h).
pub const PROT_NONE: u32 = 0;
pub const PROT_READ: u32 = 0x1;
pub const PROT_WRITE: u32 = 0x2;
pub const PROT_EXEC: u32 = 0x4;
pub const PROT_SEM: u32 = 0x8;
pub const PROT_GROWSDOWN: u32 = 0x0100_0000;
pub const PROT_GROWSUP: u32 = 0x0200_0000;
/// `MAP_*` (uapi/linux/mman.h, asm-generic).
pub const MAP_SHARED: u32 = 0x01;
pub const MAP_PRIVATE: u32 = 0x02;
pub const MAP_TYPE: u32 = 0x0f;
pub const MAP_FIXED: u32 = 0x10;
pub const MAP_ANONYMOUS: u32 = 0x20;
pub const MAP_DENYWRITE: u32 = 0x0800;
pub const MAP_NORESERVE: u32 = 0x4000;
pub const MAP_GROWSDOWN: u32 = 0x0100;
pub const MAP_LOCKED: u32 = 0x2000;
pub const MAP_HUGETLB: u32 = 0x040000;
pub const MAP_FIXED_NOREPLACE: u32 = 0x100000;
pub const MAP_POPULATE: u32 = 0x008000;
pub const MAP_NONBLOCK: u32 = 0x010000;
/// `MAP_ABOVE4G` (arch/x86/include/uapi/asm/mman.h).
pub const MAP_ABOVE4G: u32 = 0x200000;
/// `SZ_4G` low limit for `MAP_ABOVE4G`.
pub const SZ_4G: u64 = 1 << 32;
/// `MAP_32BIT` (arch/x86/include/uapi/asm/mman.h).
pub const MAP_32BIT: u32 = 0x40;
/// `MAP_32BIT` search window
/// (arch/x86/kernel/sys_x86_64.c `find_start_end`).
pub const MAP_32BIT_BEGIN: u64 = 0x4000_0000;
pub const MAP_32BIT_END: u64 = 0x8000_0000;
/// `DEFAULT_MAX_MAP_COUNT` (include/linux/mm.h).
pub const DEFAULT_MAX_MAP_COUNT: usize = 0xffff - 5;
/// `MAX_VMAS` (model capacity).
pub const MAX_VMAS: usize = 64;

/// `VM_*` flag bits (include/linux/mm.h).
pub const VM_READ: u64 = 1 << 0;
pub const VM_WRITE: u64 = 1 << 1;
pub const VM_EXEC: u64 = 1 << 2;
pub const VM_SHARED: u64 = 1 << 3;
pub const VM_MAYREAD: u64 = 1 << 4;
pub const VM_MAYWRITE: u64 = 1 << 5;
pub const VM_MAYEXEC: u64 = 1 << 6;
pub const VM_MAYSHARE: u64 = 1 << 7;
pub const VM_GROWSDOWN: u64 = 1 << 8;
pub const VM_PFNMAP: u64 = 1 << 10;
pub const VM_IO: u64 = 1 << 14;
pub const VM_NORESERVE: u64 = 1 << 21;
pub const VM_HUGETLB: u64 = 1 << 22;
pub const VM_LOCKONFAULT: u64 = 1 << 19;
pub const VM_LOCKED: u64 = 1 << 13;
pub const VM_ACCOUNT: u64 = 1 << 20;
pub const VM_DONTEXPAND: u64 = 1 << 18;
pub const VM_DONTDUMP: u64 = 1 << 26;
pub const VM_SOFTDIRTY: u64 = 1 << 27;
pub const VM_MERGEABLE: u64 = 1 << 31;
pub const VM_SEQ_READ: u64 = 1 << 15;
pub const VM_RAND_READ: u64 = 1 << 16;
pub const VM_DONTCOPY: u64 = 1 << 17;
pub const VM_WIPEONFORK: u64 = 1 << 25;
/// `VM_SPECIAL` (include/linux/mm.h): the
/// model has no `VM_MIXEDMAP`, so only the
/// `VM_IO` / `VM_DONTEXPAND` / `VM_PFNMAP`
/// legs.
pub const VM_SPECIAL: u64 = VM_IO | VM_DONTEXPAND | VM_PFNMAP;
/// `VM_ACCESS_FLAGS` (include/linux/mm.h).
pub const VM_ACCESS_FLAGS: u64 = VM_READ | VM_WRITE | VM_EXEC;
/// `VM_MAY_ACCESS` (include/linux/mm.h).
pub const VM_MAY_ACCESS: u64 = VM_MAYREAD | VM_MAYWRITE | VM_MAYEXEC;

/// `struct vm_area_struct` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmArea {
    pub vm_start: u64,
    pub vm_end: u64,
    pub vm_flags: u64,
    pub vm_pgoff: u64,
    /// The backing file handle (0 = anonymous).
    pub vm_file: usize,
    pub allocated: bool,
}

/// `struct mm_struct` value model.
#[derive(Clone, Debug)]
pub struct MmStruct {
    pub vmas: [Option<VmArea>; MAX_VMAS],
    pub map_count: usize,
    /// `mm->brk` / `mm->start_brk` (mm/mmap.c).
    pub brk: u64,
    pub start_brk: u64,
    /// `mm->locked_vm` (pages, mm/mlock.c).
    pub locked_vm: u64,
    /// `mmap_base` (x86-64: the top-down start).
    pub mmap_base: u64,
    /// `task_size` (the user address-space limit).
    pub task_size: u64,
}

impl Default for MmStruct {
    fn default() -> Self {
        MmStruct {
            vmas: core::array::from_fn(|_| None),
            map_count: 0,
            brk: 0,
            start_brk: 0,
            locked_vm: 0,
            mmap_base: 0x0000_7fff_ffff_0000,
            task_size: 0x0000_8000_0000_0000,
        }
    }
}

impl MmStruct {
    /// `find_vma()` (mm/mmap.c): the first VMA with
    /// `vm_end > addr`, if any.
    pub fn find_vma(&self, addr: u64) -> Option<&VmArea> {
        self.vmas.iter().flatten().find(|v| v.vm_end > addr)
    }

    /// `find_vma_intersection()` (mm/mmap.c): the
    /// first VMA overlapping `[start, end)`.
    pub fn find_vma_intersection(&self, start: u64, end: u64) -> Option<usize> {
        self.vmas.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|v| v.vm_start < end && start < v.vm_end)
        })
    }
}

/// The VMA-store surface the `do_mmap` family operates on.
/// `MmStruct` keeps records in an inline array; `SlabMmStruct`
/// keeps them in SLUB backing behind a handle -> address map.
/// `find_vma` returns a `VmArea` by value so backing stores (which
/// cannot lend a reference into backing) implement it directly.
pub trait VmaStore {
    fn map_count(&self) -> usize;
    fn task_size(&self) -> u64;
    fn mmap_base(&self) -> u64;
    fn add_locked_vm(&mut self, delta: i64);
    fn find_vma(&self, addr: u64) -> Option<VmArea>;
    fn find_vma_intersection(&self, start: u64, end: u64) -> Option<usize>;
    fn for_each_vma(&self, f: &mut dyn FnMut(&VmArea));
    /// Insert with the `vma_merge` prev/next merge legs
    /// (`insert_region`); callers reject overlaps first.
    fn insert_region(
        &mut self,
        start: u64,
        end: u64,
        flags: u64,
        pgoff: u64,
        file: usize,
    ) -> Result<u64, i32>;
    /// Rebuild the store from a dense, sorted VMA list.
    fn replace_all(&mut self, vmas: &[VmArea]) -> Result<(), i32>;
    /// The record at slot `idx`, by value.
    fn get(&self, idx: usize) -> Option<VmArea>;
    /// Replace the record at slot `idx`.
    fn set(&mut self, idx: usize, vma: VmArea) -> bool;
    /// Remove the slot at `idx`, freeing its backing object.
    fn remove_at(&mut self, idx: usize) -> bool;
    /// Split the VMA at slot `idx` at `addr`; returns the right slot.
    fn split_vma(&mut self, idx: usize, addr: u64) -> Result<usize, i32>;
    fn brk(&self) -> u64;
    fn set_brk(&mut self, brk: u64);
    fn start_brk(&self) -> u64;
    fn locked_vm(&self) -> u64;

    /// `vma_merge` pass: adjacent VMAs with identical flags and
    /// file, contiguous `pgoff`, and no special flags coalesce.
    fn merge_adjacent(&mut self) {
        let mut i = 0;
        while i + 1 < self.map_count() {
            let (Some(a), Some(b)) = (self.get(i), self.get(i + 1)) else {
                i += 1;
                continue;
            };
            if a.vm_end == b.vm_start
                && a.vm_flags == b.vm_flags
                && a.vm_file == b.vm_file
                && a.vm_flags & VM_SPECIAL == 0
                && a.vm_pgoff + ((a.vm_end - a.vm_start) >> PAGE_SHIFT) == b.vm_pgoff
            {
                self.set(i, VmArea { vm_end: b.vm_end, ..a });
                self.remove_at(i + 1);
            } else {
                i += 1;
            }
        }
    }
}

impl VmaStore for MmStruct {
    fn map_count(&self) -> usize {
        self.map_count
    }
    fn task_size(&self) -> u64 {
        self.task_size
    }
    fn mmap_base(&self) -> u64 {
        self.mmap_base
    }
    fn add_locked_vm(&mut self, delta: i64) {
        if delta >= 0 {
            self.locked_vm = self.locked_vm.saturating_add(delta as u64);
        } else {
            self.locked_vm = self.locked_vm.saturating_sub((-delta) as u64);
        }
    }
    fn find_vma(&self, addr: u64) -> Option<VmArea> {
        self.find_vma(addr).copied()
    }
    fn find_vma_intersection(&self, start: u64, end: u64) -> Option<usize> {
        MmStruct::find_vma_intersection(self, start, end)
    }
    fn for_each_vma(&self, f: &mut dyn FnMut(&VmArea)) {
        for v in self.vmas.iter().flatten() {
            f(v);
        }
    }
    fn insert_region(
        &mut self,
        start: u64,
        end: u64,
        flags: u64,
        pgoff: u64,
        file: usize,
    ) -> Result<u64, i32> {
        insert_region(self, start, end, flags, pgoff, file)
    }
    fn replace_all(&mut self, vmas: &[VmArea]) -> Result<(), i32> {
        if vmas.len() > MAX_VMAS {
            return Err(-12);
        }
        self.vmas = core::array::from_fn(|i| vmas.get(i).copied());
        self.map_count = vmas.len();
        Ok(())
    }
    fn get(&self, idx: usize) -> Option<VmArea> {
        self.vmas.get(idx).copied().flatten()
    }
    fn set(&mut self, idx: usize, vma: VmArea) -> bool {
        match self.vmas.get_mut(idx) {
            Some(slot) => {
                *slot = Some(vma);
                true
            }
            None => false,
        }
    }
    fn remove_at(&mut self, idx: usize) -> bool {
        if idx >= self.map_count {
            return false;
        }
        for j in idx..self.map_count - 1 {
            self.vmas[j] = self.vmas[j + 1].take();
        }
        self.vmas[self.map_count - 1] = None;
        self.map_count -= 1;
        true
    }
    fn split_vma(&mut self, idx: usize, addr: u64) -> Result<usize, i32> {
        split_vma(self, idx, addr)
    }
    fn brk(&self) -> u64 {
        self.brk
    }
    fn set_brk(&mut self, brk: u64) {
        self.brk = brk;
    }
    fn start_brk(&self) -> u64 {
        self.start_brk
    }
    fn locked_vm(&self) -> u64 {
        self.locked_vm
    }
}

/// `get_unmapped_area()` first-fit (mm/mmap.c):
/// from `mmap_base` upward, return the first
/// page-aligned gap of at least `len`. The
/// `hint` is rounded to a page boundary first.
/// Top-down search (`__get_unmapped_area`,
/// `VM_UNMAPPED_AREA_TOPDOWN`): the highest
/// page-aligned gap of at least `len` below
/// `mmap_base`, returned top-aligned.
fn get_unmapped_area_topdown<S: VmaStore>(mm: &S, len: u64) -> Option<u64> {
    let mut best: Option<u64> = None;
    let mut gap_start = PAGE_SIZE;
    mm.for_each_vma(&mut |v| {
        if v.vm_start >= gap_start && v.vm_start - gap_start >= len {
            best = Some(page_align(v.vm_start - len));
        }
        gap_start = gap_start.max(v.vm_end);
    });
    if mm.mmap_base() > gap_start && mm.mmap_base() - gap_start >= len {
        best = Some(page_align(mm.mmap_base() - len));
    }
    best
}

pub fn get_unmapped_area<S: VmaStore>(mm: &S, hint: u64, len: u64) -> Option<u64> {
    // A zero hint means "no hint": the x86-64
    // top-down search from `mmap_base`.
    if hint == 0 {
        return get_unmapped_area_topdown(mm, len);
    }
    let addr = page_align(hint);
    if addr.checked_add(len).is_none() || addr + len > mm.task_size() {
        return get_unmapped_area_topdown(mm, len);
    }
    match mm.find_vma(addr) {
        // The hint fits before the next VMA.
        None => Some(addr),
        Some(v) if addr + len <= v.vm_start => Some(addr),
        // An overlapping hint goes straight
        // to the top-down search (upstream
        // `__get_unmapped_area` does not scan
        // upward from the hint).
        Some(_) => get_unmapped_area_topdown(mm, len),
    }
}

/// `MAP_32BIT` bottom-up search
/// (arch/x86/kernel/sys_x86_64.c): first-fit
/// from `MAP_32BIT_BEGIN` (0x40000000,
/// unrandomized in this model) up to
/// `MAP_32BIT_END` (0x80000000), skipping
/// existing VMAs.
pub fn get_unmapped_area_32bit<S: VmaStore>(mm: &S, len: u64) -> Option<u64> {
    let mut addr = MAP_32BIT_BEGIN;
    loop {
        if addr.checked_add(len).is_none() || addr + len > MAP_32BIT_END {
            return None;
        }
        match mm.find_vma(addr) {
            None => return Some(addr),
            Some(v) if addr + len <= v.vm_start => return Some(addr),
            Some(v) => {
                addr = page_align(v.vm_end);
            }
        }
    }
}

/// `mmap_region()` insertion (mm/mmap.c): reject
/// overlaps and a full table, merge with an
/// adjacent VMA when `vma_mergeable`, else
/// insert sorted and bump `map_count`. `flags`
/// are the already-translated `vm_flags`.
pub fn mmap_region<S: VmaStore>(
    mm: &mut S,
    start: u64,
    end: u64,
    flags: u64,
    pgoff: u64,
    file: usize,
) -> Result<u64, i32> {
    if mm.find_vma_intersection(start, end).is_some() {
        return Err(-12); // -ENOMEM (overlap)
    }
    if start >= end {
        return Err(-22);
    }
    let flags = if flags & VM_SPECIAL != 0 {
        flags & !VM_LOCKED
    } else {
        flags
    };
    mm.insert_region(start, end, flags, pgoff, file)?;
    if flags & VM_LOCKED != 0 {
        mm.add_locked_vm(((end - start) >> PAGE_SHIFT) as i64);
    }
    Ok(start)
}

fn insert_region(
    mm: &mut MmStruct,
    start: u64,
    end: u64,
    flags: u64,
    pgoff: u64,
    file: usize,
) -> Result<u64, i32> {
    // Merge with the previous VMA if adjacent and
    // mergeable; then with the next if the
    // extended range is still mergeable.
    let prev = mm
        .vmas
        .iter()
        .flatten()
        .rev()
        .find(|v| v.vm_end <= start)
        .copied();
    if let Some(prev) = prev {
        if prev.vm_end == start
            && prev.vm_flags == flags
            && prev.vm_file == file
            && prev.vm_flags & VM_SPECIAL == 0
            && prev.vm_pgoff + ((prev.vm_end - prev.vm_start) >> PAGE_SHIFT) == pgoff
        {
            let idx = mm
                .vmas
                .iter()
                .position(|s| s.as_ref().is_some_and(|v| v.vm_start == prev.vm_start))
                .unwrap();
            let mut merged = prev;
            merged.vm_end = end;
            // Next VMA merge (pgoff of `next` follows
            // the new range).
            let next_idx = mm
                .vmas
                .iter()
                .position(|s| s.as_ref().is_some_and(|v| v.vm_start == end));
            if let Some(ni) = next_idx {
                let next = mm.vmas[ni].unwrap();
                if next.vm_flags == flags
                    && next.vm_file == file
                    && next.vm_flags & VM_SPECIAL == 0
                    && next.vm_pgoff == pgoff + ((end - start) >> PAGE_SHIFT)
                {
                    merged.vm_end = next.vm_end;
                    // Remove the next slot, shifting
                    // the dense prefix down by one.
                    for j in ni..mm.map_count - 1 {
                        mm.vmas[j] = mm.vmas[j + 1].take();
                    }
                    mm.vmas[mm.map_count - 1] = None;
                    mm.map_count -= 1;
                    let mi = mm
                        .vmas
                        .iter()
                        .position(|s| s.as_ref().is_some_and(|v| v.vm_start == prev.vm_start))
                        .unwrap();
                    mm.vmas[mi] = Some(merged);
                    return Ok(start);
                }
            }
            mm.vmas[idx] = Some(merged);
            return Ok(start);
        }
    }
    // No previous merge: try merging with the
    // next VMA (top-down placements insert
    // below an existing VMA).
    if let Some(ni) = mm
        .vmas
        .iter()
        .position(|s| s.as_ref().is_some_and(|v| v.vm_start == end))
    {
        let next = mm.vmas[ni].unwrap();
        if next.vm_flags == flags
            && next.vm_file == file
            && next.vm_flags & VM_SPECIAL == 0
            && next.vm_pgoff == pgoff + ((end - start) >> PAGE_SHIFT)
        {
            mm.vmas[ni] = Some(VmArea {
                vm_start: start,
                vm_pgoff: pgoff,
                ..next
            });
            return Ok(start);
        }
    }
    if mm.map_count >= MAX_VMAS {
        return Err(-12);
    }
    // The occupied slots are dense at `[0, map_count)`
    // in ascending `vm_start` order.
    let pos = mm.vmas[..mm.map_count]
        .iter()
        .filter(|s| s.as_ref().is_some_and(|v| v.vm_start < start))
        .count();
    for i in (pos..mm.map_count).rev() {
        mm.vmas[i + 1] = mm.vmas[i].take();
    }
    mm.vmas[pos] = Some(VmArea {
        vm_start: start,
        vm_end: end,
        vm_flags: flags,
        vm_pgoff: pgoff,
        vm_file: file,
        allocated: true,
    });
    mm.map_count += 1;
    Ok(start)
}

/// Translate `prot` / `flags` into `vm_flags`
/// (`calc_vm_prot_bits` + `calc_vm_flag_bits` +
/// the `do_mmap` MAY* / SHARED legs): access
/// bits from `prot`, all three `MAY*` bits
/// always, `VM_SHARED`/`VM_MAYSHARE` only for
/// `MAP_SHARED`.
pub fn vm_flags_from(prot: u32, flags: u32) -> u64 {
    let mut vm_flags = 0;
    if prot & PROT_READ != 0 {
        vm_flags |= VM_READ;
    }
    if prot & PROT_WRITE != 0 {
        vm_flags |= VM_WRITE;
    }
    if prot & PROT_EXEC != 0 {
        vm_flags |= VM_EXEC;
    }
    vm_flags |= VM_MAYREAD | VM_MAYWRITE | VM_MAYEXEC;
    if flags & MAP_SHARED != 0 {
        vm_flags |= VM_SHARED | VM_MAYSHARE;
    }
    if flags & MAP_GROWSDOWN != 0 {
        vm_flags |= VM_GROWSDOWN;
    }
    if flags & MAP_LOCKED != 0 {
        vm_flags |= VM_LOCKED;
    }
    if flags & MAP_HUGETLB != 0 {
        vm_flags |= VM_HUGETLB;
    }
    // `MAP_NORESERVE` sets `VM_NORESERVE` unless
    // `sysctl_overcommit_memory == OVERCOMMIT_NEVER`
    // (mm/mmap.c:563); the model assumes the
    // default overcommit policy.
    if flags & MAP_NORESERVE != 0 {
        vm_flags |= VM_NORESERVE;
    }
    vm_flags
}

/// `do_vmi_munmap()` (mm/vma.c:1751): unaligned
/// start, out-of-range, or a zero-length aligned
/// range is `-EINVAL`; a range with no overlapping
/// VMA is a successful no-op. Overlapping VMAs
/// are removed, or split/trimmed at the range
/// boundaries (`do_vmi_align_munmap` model).
pub fn do_munmap<S: VmaStore>(mm: &mut S, start: u64, len: u64) -> Result<(), i32> {
    if start & (PAGE_SIZE - 1) != 0
        || start > mm.task_size()
        || len > mm.task_size().saturating_sub(start)
    {
        return Err(-22); // -EINVAL
    }
    let end = start.checked_add(page_align(len)).ok_or(-22)?;
    if end == start {
        return Err(-22);
    }
    // Only an interior cut can require an extra slot. Reject it before
    // mutation while allowing trims and complete removals at capacity.
    let mut interior = false;
    mm.for_each_vma(&mut |v| {
        if v.vm_start < start && end < v.vm_end {
            interior = true;
        }
    });
    if mm.map_count() == MAX_VMAS && interior {
        return Err(-12);
    }
    let mut unlocked: u64 = 0;
    let mut changed = false;
    // Rewrite the list: keep VMAs outside the range,
    // shrink or split those straddling a boundary.
    let mut out: [Option<VmArea>; MAX_VMAS] = core::array::from_fn(|_| None);
    let mut n = 0;
    mm.for_each_vma(&mut |slot| {
        if slot.vm_end <= start || slot.vm_start >= end {
            out[n] = Some(*slot);
            n += 1;
            return;
        }
        changed = true;
        if slot.vm_flags & VM_LOCKED != 0 {
            unlocked += (slot.vm_end.min(end) - slot.vm_start.max(start)) >> PAGE_SHIFT;
        }
        // Left remainder.
        if slot.vm_start < start {
            let mut v = *slot;
            v.vm_end = start;
            out[n] = Some(v);
            n += 1;
        }
        // Right remainder.
        if slot.vm_end > end {
            let mut v = *slot;
            v.vm_start = end;
            v.vm_pgoff += (end - slot.vm_start) >> PAGE_SHIFT;
            out[n] = Some(v);
            n += 1;
        }
    });
    if !changed {
        return Ok(()); // No overlap: successful no-op, state untouched.
    }
    let mut survivors = [VmArea::default(); MAX_VMAS];
    for (i, slot) in out[..n].iter().enumerate() {
        survivors[i] = slot.expect("dense survivor prefix");
    }
    mm.replace_all(&survivors[..n])?;
    mm.add_locked_vm(-(unlocked as i64));
    Ok(())
}

/// `split_vma()` (mm/vma.c): split the VMA at
/// `addr`, inserting a clone for the right part
/// with `vm_pgoff` advanced. Returns the index of
/// the new right part.
fn split_vma(mm: &mut MmStruct, idx: usize, addr: u64) -> Result<usize, i32> {
    let Some(v) = mm.vmas[idx] else {
        return Err(-22);
    };
    if addr <= v.vm_start || addr >= v.vm_end {
        return Err(-22);
    }
    if mm.map_count >= MAX_VMAS {
        return Err(-12);
    }
    for i in (idx + 1..mm.map_count).rev() {
        mm.vmas[i + 1] = mm.vmas[i].take();
    }
    let mut right = v;
    right.vm_start = addr;
    right.vm_pgoff += (addr - v.vm_start) >> PAGE_SHIFT;
    mm.vmas[idx].as_mut().unwrap().vm_end = addr;
    mm.vmas[idx + 1] = Some(right);
    mm.map_count += 1;
    Ok(idx + 1)
}

/// `do_mprotect_pkey()` (mm/mprotect.c:871) with
/// `pkey == -1`: grow-bit and alignment validation,
/// `arch_validate_prot`, first-VMA coverage, then
/// per-VMA access-bit changes (split at the range
/// boundaries; a `prot` bit without its `MAY*`
/// bit is `-EACCES`).
#[allow(clippy::too_many_arguments)] // the pinned do_mprotect_pkey context
pub fn do_mprotect<S: VmaStore>(
    mm: &mut S,
    start: u64,
    len: u64,
    prot: u32,
    read_implies_exec: bool,
) -> Result<(), i32> {
    let grows = prot & (PROT_GROWSDOWN | PROT_GROWSUP);
    if grows == (PROT_GROWSDOWN | PROT_GROWSUP) {
        return Err(-22); // -EINVAL
    }
    if start & (PAGE_SIZE - 1) != 0 {
        return Err(-22);
    }
    if len == 0 {
        return Ok(());
    }
    let len = page_align(len);
    let end = start.checked_add(len).ok_or(-12)?;
    if end <= start {
        return Err(-12);
    }
    let prot = prot & !(PROT_GROWSDOWN | PROT_GROWSUP);
    if prot & !(PROT_READ | PROT_WRITE | PROT_EXEC | PROT_SEM) != 0 {
        return Err(-22);
    }
    let Some(first) = mm.find_vma(start) else {
        return Err(-12);
    };
    if first.vm_start >= end || (grows == 0 && first.vm_start > start) {
        return Err(-12);
    }
    let mut cursor = start;
    if grows == PROT_GROWSDOWN {
        if first.vm_flags & VM_GROWSDOWN == 0 {
            return Err(-22);
        }
        cursor = first.vm_start;
    } else if grows == PROT_GROWSUP {
        // x86-64 has no upward-growing VMAs.
        return Err(if first.vm_start > start { -12 } else { -22 });
    }
    let requested = vm_flags_from(prot, 0) & VM_ACCESS_FLAGS;
    let mut i = 0;
    while cursor < end {
        while i < mm.map_count() {
            match mm.get(i) {
                Some(v) if v.vm_end <= cursor => i += 1,
                _ => break,
            }
        }
        let Some(v) = mm.get(i) else {
            mm.merge_adjacent();
            return Err(-12);
        };
        if v.vm_start > cursor {
            mm.merge_adjacent();
            return Err(-12);
        }
        let mut bits = requested;
        if read_implies_exec && prot & PROT_READ != 0 && v.vm_flags & VM_MAYEXEC != 0 {
            bits |= VM_EXEC;
        }
        // Permission checks precede mprotect_fixup and its splits.
        if bits & VM_READ != 0 && v.vm_flags & VM_MAYREAD == 0
            || bits & VM_WRITE != 0 && v.vm_flags & VM_MAYWRITE == 0
            || bits & VM_EXEC != 0 && v.vm_flags & VM_MAYEXEC == 0
        {
            mm.merge_adjacent();
            return Err(-13);
        }
        if bits != v.vm_flags & VM_ACCESS_FLAGS {
            if v.vm_start < cursor {
                i = mm.split_vma(i, cursor)?;
            }
            if v.vm_end > end {
                mm.split_vma(i, end)?;
            }
            let current = mm.get(i).expect("split VMA");
            mm.set(i, VmArea {
                vm_flags: (current.vm_flags & !VM_ACCESS_FLAGS) | bits,
                ..current
            });
        }
        cursor = v.vm_end.min(end);
        i += 1;
    }
    // `mprotect_fixup` merges VMAs whose flags
    // became identical again.
    mm.merge_adjacent();
    Ok(())
}

/// `MREMAP_*` (uapi/linux/mman.h).
pub const MREMAP_MAYMOVE: u32 = 1;
pub const MREMAP_FIXED: u32 = 2;
pub const MREMAP_DONTUNMAP: u32 = 4;

/// `do_mremap()` (mm/mremap.c:2022): the
/// `check_mremap_params` gates, then shrink,
/// grow-in-place, or move (with `MREMAP_FIXED` /
/// `MREMAP_MAYMOVE`). `MREMAP_DONTUNMAP` leaves
/// the source mapping intact.
#[allow(clippy::too_many_arguments)] // the pinned do_mremap context
pub fn do_mremap<S: VmaStore>(
    mm: &mut S,
    addr: u64,
    old_len: u64,
    new_len: u64,
    flags: u32,
    new_addr: u64,
) -> Result<u64, i32> {
    let old_len = page_align(old_len);
    let new_len = page_align(new_len);
    if flags & !(MREMAP_MAYMOVE | MREMAP_FIXED | MREMAP_DONTUNMAP) != 0 {
        return Err(-22); // -EINVAL
    }
    if addr & (PAGE_SIZE - 1) != 0 {
        return Err(-22);
    }
    if new_len == 0 || new_len > mm.task_size() {
        return Err(-22);
    }
    let implies_new_addr =
        flags & MREMAP_FIXED != 0 || (flags & MREMAP_MAYMOVE != 0 && new_addr != 0);
    if implies_new_addr {
        if new_addr > mm.task_size().saturating_sub(new_len) || new_addr & (PAGE_SIZE - 1) != 0 {
            return Err(-22);
        }
        if flags & MREMAP_FIXED != 0 && flags & MREMAP_MAYMOVE == 0 {
            return Err(-22);
        }
        if flags & MREMAP_DONTUNMAP != 0 && old_len != new_len {
            return Err(-22);
        }
    }
    let Some(vma_idx) = (0..mm.map_count()).find(|&i| {
        mm.get(i)
            .is_some_and(|v| v.vm_start <= addr && addr < v.vm_end)
    }) else {
        return Err(-22);
    };
    let vma = mm.get(vma_idx).expect("containing VMA");
    if old_len > vma.vm_end - addr {
        return Err(-22);
    }
    if new_len < old_len && !implies_new_addr {
        do_munmap(mm, addr + new_len, old_len - new_len)?;
        return Ok(addr);
    }
    if new_len == old_len && !implies_new_addr {
        return Ok(addr);
    }
    // Grow in place when the following VMA leaves
    // room and no move was requested.
    if !implies_new_addr {
        let next_start = mm
            .get(vma_idx + 1)
            .map(|v| v.vm_start);
        if addr + old_len == vma.vm_end
            && addr + new_len <= next_start.unwrap_or_else(|| mm.task_size())
            && addr + new_len <= mm.task_size()
        {
            if vma.vm_flags & VM_LOCKED != 0 {
                mm.add_locked_vm(((new_len - old_len) >> PAGE_SHIFT) as i64);
            }
            let current = mm.get(vma_idx).expect("growing VMA");
            mm.set(vma_idx, VmArea {
                vm_end: addr + new_len,
                ..current
            });
            return Ok(addr);
        }
        // `MREMAP_MAYMOVE` without a hint: fall
        // through to the move path below.
        if flags & MREMAP_MAYMOVE == 0 {
            return Err(-12); // -ENOMEM
        }
    }
    // Move: allocate the target (fixed or first-fit).
    let target = if flags & MREMAP_FIXED != 0 {
        if mm
            .find_vma_intersection(new_addr, new_addr + new_len)
            .is_some()
        {
            return Err(-22);
        }
        new_addr
    } else {
        match get_unmapped_area(mm, new_addr, new_len) {
            Some(a) => a,
            None => return Err(-12),
        }
    };
    let new_vma = VmArea {
        vm_start: target,
        vm_end: target + new_len,
        vm_flags: vma.vm_flags,
        vm_pgoff: vma.vm_pgoff + ((addr - vma.vm_start) >> PAGE_SHIFT),
        vm_file: vma.vm_file,
        allocated: true,
    };
    mmap_region(
        mm,
        new_vma.vm_start,
        new_vma.vm_end,
        new_vma.vm_flags,
        new_vma.vm_pgoff,
        new_vma.vm_file,
    )?;
    if flags & MREMAP_DONTUNMAP == 0 {
        // Unmap exactly the source range; the new
        // VMA is disjoint, so `do_munmap` splits,
        // trims, or removes the source correctly.
        do_munmap(mm, addr, old_len)?;
    }
    Ok(target)
}

/// `MADV_*` (uapi/asm-generic/mman-common.h).
pub const MADV_NORMAL: i32 = 0;
pub const MADV_RANDOM: i32 = 1;
pub const MADV_SEQUENTIAL: i32 = 2;
pub const MADV_WILLNEED: i32 = 3;
pub const MADV_DONTNEED: i32 = 4;
pub const MADV_FREE: i32 = 8;
pub const MADV_REMOVE: i32 = 9;
pub const MADV_DONTFORK: i32 = 10;
pub const MADV_DOFORK: i32 = 11;
pub const MADV_DONTDUMP: i32 = 16;
pub const MADV_DODUMP: i32 = 17;
pub const MADV_WIPEONFORK: i32 = 18;
pub const MADV_KEEPONFORK: i32 = 19;
pub const MADV_COLD: i32 = 20;
pub const MADV_PAGEOUT: i32 = 21;
pub const MADV_POPULATE_READ: i32 = 22;
pub const MADV_POPULATE_WRITE: i32 = 23;
pub const MADV_DONTNEED_LOCKED: i32 = 24;

/// `madvise_behavior_valid()` (mm/madvise.c)
/// for the pinned config (`CONFIG_KSM` and
/// `CONFIG_TRANSPARENT_HUGEPAGE` unset, no
/// memory-failure): KSM / THP / collapse /
/// guard / poison behaviors are invalid.
fn madvise_behavior_valid(behavior: i32) -> bool {
    matches!(
        behavior,
        MADV_NORMAL
            | MADV_RANDOM
            | MADV_SEQUENTIAL
            | MADV_WILLNEED
            | MADV_DONTNEED
            | MADV_FREE
            | MADV_REMOVE
            | MADV_DONTFORK
            | MADV_DOFORK
            | MADV_DONTDUMP
            | MADV_DODUMP
            | MADV_WIPEONFORK
            | MADV_KEEPONFORK
            | MADV_COLD
            | MADV_PAGEOUT
            | MADV_POPULATE_READ
            | MADV_POPULATE_WRITE
            | MADV_DONTNEED_LOCKED
    )
}

/// `do_madvise()` (mm/madvise.c:2007): behavior
/// validity and `check_input_range` gates, then
/// the `madvise_walk_vmas` coverage walk — a
/// gap inside the range yields `-ENOMEM` (after
/// applying the behavior to the VMAs found), as
/// upstream does. Flag behaviors rewrite
/// `vm_flags` per VMA; `MADV_REMOVE` unmaps via
/// `do_munmap`; page-level behaviors
/// (`WILLNEED` / `DONTNEED` / `FREE` / `COLD` /
/// `PAGEOUT` / `POPULATE_*`) have no VMA-level
/// effect in this model.
pub fn do_madvise<S: VmaStore>(mm: &mut S, start: u64, len_in: u64, behavior: i32) -> Result<(), i32> {
    if !madvise_behavior_valid(behavior) {
        return Err(-22); // -EINVAL
    }
    if start & (PAGE_SIZE - 1) != 0 {
        return Err(-22);
    }
    let len = page_align(len_in);
    if len_in != 0 && len == 0 {
        return Err(-22);
    }
    if start.checked_add(len).is_none() {
        return Err(-22);
    }
    if len_in == 0 {
        return Ok(());
    }
    let end = start + len;
    // Coverage walk: collect overlapping VMAs
    // and detect gaps (head, middle, trailing).
    let mut idxs: [usize; MAX_VMAS] = [0; MAX_VMAS];
    let mut n = 0;
    let mut cursor = start;
    let mut gap = false;
    for i in 0..mm.map_count() {
        let Some(v) = mm.get(i) else { continue };
        if v.vm_end <= start || v.vm_start >= end {
            continue;
        }
        if v.vm_start > cursor {
            gap = true;
        }
        cursor = cursor.max(v.vm_end);
        idxs[n] = i;
        n += 1;
    }
    if n == 0 {
        return Err(-12); // -ENOMEM
    }
    if cursor < end {
        gap = true;
    }
    if behavior == MADV_REMOVE {
        do_munmap(mm, start, len)?;
        return if gap { Err(-12) } else { Ok(()) };
    }
    for &i in &idxs[..n] {
        let v = mm.get(i).expect("madvise VMA");
        let mut flags = v.vm_flags;
        match behavior {
            MADV_NORMAL => flags &= !(VM_SEQ_READ | VM_RAND_READ),
            MADV_SEQUENTIAL => flags = (flags & !VM_RAND_READ) | VM_SEQ_READ,
            MADV_RANDOM => flags = (flags & !VM_SEQ_READ) | VM_RAND_READ,
            MADV_DONTFORK => flags |= VM_DONTCOPY,
            MADV_DOFORK => {
                if flags & VM_SPECIAL != 0 {
                    return Err(-22);
                }
                flags &= !VM_DONTCOPY;
            }
            MADV_WIPEONFORK => {
                if v.vm_file != 0 || flags & VM_SHARED != 0 {
                    return Err(-22);
                }
                flags |= VM_WIPEONFORK;
            }
            MADV_KEEPONFORK => flags &= !VM_WIPEONFORK,
            MADV_DONTDUMP => flags |= VM_DONTDUMP,
            MADV_DODUMP => {
                if flags & VM_SPECIAL != 0 {
                    return Err(-22);
                }
                flags &= !VM_DONTDUMP;
            }
            // Page-level behaviors: no VMA state.
            _ => {}
        }
        mm.set(i, VmArea {
            vm_flags: flags,
            ..v
        });
    }
    mm.merge_adjacent();
    if gap {
        return Err(-12); // -ENOMEM
    }
    Ok(())
}

/// `FMODE_READ` / `FMODE_WRITE` (include/linux/fs.h).
pub const FMODE_READ: u32 = 1 << 0;
pub const FMODE_WRITE: u32 = 1 << 1;

/// Backing-file state for the `mmap_region` file
/// legs (mm/mmap.c): access mode, append/swap
/// markers, `path_noexec`, `can_mmap_file`, and
/// the `memfd_check_seals_mmap` result (0 = ok,
/// else the errno to return).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileMap {
    pub f_mode: u32,
    pub is_append: bool,
    pub is_swapfile: bool,
    pub noexec: bool,
    pub can_mmap: bool,
    pub seals_err: i32,
}

/// `stack_guard_gap` default (mm/mmap.c:955).
pub const STACK_GUARD_GAP: u64 = 256 << PAGE_SHIFT;

/// `brk()` syscall (mm/mmap.c): shrink by
/// unmapping `[newbrk, oldbrk)`; grow by
/// extending the VMA ending at `oldbrk` or
/// creating a new anonymous data VMA
/// (`do_brk_flags`). Failures return the
/// previous `brk` unchanged. No heap is set
/// up when `mm.brk == 0`, so growth starts
/// from `mm.start_brk`.
pub fn do_brk<S: VmaStore>(mm: &mut S, brk: u64, max_map_count: usize) -> u64 {
    let newbrk = page_align(brk);
    let oldbrk = mm.brk();
    let base = if oldbrk == 0 { mm.start_brk() } else { oldbrk };
    if brk <= oldbrk && oldbrk != 0 {
        if newbrk >= oldbrk {
            // Aligned request unchanged: only the
            // recorded brk moves.
            mm.set_brk(brk);
            return brk;
        }
        // Shrink: need a VMA containing `newbrk`
        // (the brk VMA); a gap before it rejects.
        let Some(v) = mm.find_vma(newbrk) else {
            return oldbrk;
        };
        if v.vm_start > newbrk {
            return oldbrk;
        }
        if do_munmap(mm, newbrk, oldbrk - newbrk).is_err() {
            return oldbrk;
        }
        mm.set_brk(brk);
        return brk;
    }
    if newbrk <= base || newbrk <= oldbrk {
        return oldbrk;
    }
    // Grow: the next VMA must clear the guard gap.
    let mut next: Option<VmArea> = None;
    mm.for_each_vma(&mut |v| {
        if next.is_none() && v.vm_start >= newbrk {
            next = Some(*v);
        }
    });
    if let Some(next) = next {
        if next.vm_start < newbrk + PAGE_SIZE + STACK_GUARD_GAP {
            return oldbrk;
        }
    }
    if mm.map_count() > max_map_count {
        return oldbrk;
    }
    // Extend the VMA ending exactly at `base`.
    if let Some(i) = (0..mm.map_count()).find(|&i| {
        mm.get(i).is_some_and(|v| v.vm_end == base)
    }) {
        let current = mm.get(i).expect("brk VMA");
        mm.set(i, VmArea {
            vm_end: newbrk,
            ..current
        });
        mm.set_brk(brk);
        mm.merge_adjacent();
        return brk;
    }
    let data_flags = VM_READ | VM_WRITE | VM_MAYREAD | VM_MAYWRITE | VM_MAYEXEC;
    if mmap_region(mm, base, newbrk, data_flags, base >> PAGE_SHIFT, 0).is_err() {
        return oldbrk;
    }
    mm.set_brk(brk);
    brk
}

/// `do_mlock()` (mm/mlock.c:619): align the range
/// down/up, gate on `can_do_mlock` and the
/// `RLIMIT_MEMLOCK` accounting (already-locked
/// pages in the range are not double-counted),
/// then split at the boundaries and set/clear
/// `VM_LOCKED`, tracking `locked_vm`. Special
/// VMAs (`VM_SPECIAL`) are skipped, as upstream
/// `vma_supports_mlock` does. `munlock` is the
/// same walk with `lock == false`.
#[allow(clippy::too_many_arguments)] // the pinned do_mlock context
pub fn do_mlock<S: VmaStore>(
    mm: &mut S,
    start: u64,
    len: u64,
    lock: bool,
    memlock_limit_pages: u64,
    cap_ipc_lock: bool,
    can_do_mlock: bool,
) -> Result<(), i32> {
    if !can_do_mlock {
        return Err(-1); // -EPERM
    }
    let off = start & (PAGE_SIZE - 1);
    let len = page_align(len.checked_add(off).ok_or(-22)?);
    let start = start & !(PAGE_SIZE - 1);
    if len == 0 {
        return Ok(());
    }
    let end = start.checked_add(len).ok_or(-22)?;
    let mut locked = (len >> PAGE_SHIFT) + mm.locked_vm();
    if locked > memlock_limit_pages && !cap_ipc_lock {
        // Already-locked pages in the range do
        // not count toward the new increment.
        let mut already: u64 = 0;
        mm.for_each_vma(&mut |v| {
            if v.vm_flags & VM_LOCKED != 0 && v.vm_start < end && start < v.vm_end {
                already += (v.vm_end.min(end) - v.vm_start.max(start)) >> PAGE_SHIFT;
            }
        });
        locked -= already.min(locked);
    }
    if locked > memlock_limit_pages && !cap_ipc_lock {
        return Err(-12); // -ENOMEM
    }
    let mut i = 0;
    while i < mm.map_count() {
        let Some(v) = mm.get(i) else {
            i += 1;
            continue;
        };
        if v.vm_end <= start || v.vm_start >= end {
            i += 1;
            continue;
        }
        if v.vm_start < start {
            i = mm.split_vma(i, start)?;
        }
        let v = mm.get(i).expect("split VMA");
        if v.vm_end > end {
            mm.split_vma(i, end)?;
        }
        let v = mm.get(i).expect("split VMA");
        if v.vm_flags & VM_SPECIAL == 0 {
            let was_locked = v.vm_flags & VM_LOCKED != 0;
            if lock && !was_locked {
                mm.add_locked_vm(((v.vm_end - v.vm_start) >> PAGE_SHIFT) as i64);
            } else if !lock && was_locked {
                mm.add_locked_vm(-(((v.vm_end - v.vm_start) >> PAGE_SHIFT) as i64));
            }
            let flags = if lock {
                v.vm_flags | VM_LOCKED
            } else {
                v.vm_flags & !VM_LOCKED
            };
            mm.set(i, VmArea {
                vm_flags: flags,
                ..v
            });
        }
        i += 1;
    }
    // `mlock_fixup` merges VMAs whose flags
    // became identical again.
    mm.merge_adjacent();
    Ok(())
}

/// `do_munlock()` (mm/mlock.c): unlock the range.
#[allow(clippy::too_many_arguments)] // the pinned do_mlock context
pub fn do_munlock<S: VmaStore>(
    mm: &mut S,
    start: u64,
    len: u64,
    memlock_limit_pages: u64,
    cap_ipc_lock: bool,
    can_do_mlock: bool,
) -> Result<(), i32> {
    do_mlock(
        mm,
        start,
        len,
        false,
        memlock_limit_pages,
        cap_ipc_lock,
        can_do_mlock,
    )
}

/// `remap_file_pages()` (mm/mmap.c:1101): the
/// deprecated emulation. `prot` must be 0;
/// the target must be a shared file VMA
/// (contiguous same-file/same-flags VMAs may
/// extend the range); the range is then
/// re-mapped at `pgoff` with
/// `MAP_SHARED | MAP_FIXED | MAP_POPULATE`
/// (plus `MAP_LOCKED` when the source was
/// locked) via `do_mmap_file`.
pub fn remap_file_pages<S: VmaStore>(
    mm: &mut S,
    start: u64,
    size: u64,
    prot: u32,
    pgoff: u64,
    flags: u32,
    max_map_count: usize,
) -> Result<(), i32> {
    if prot != 0 {
        return Err(-22); // -EINVAL
    }
    let start = start & !(PAGE_SIZE - 1);
    let size = size & !(PAGE_SIZE - 1);
    if start.checked_add(size).is_none() || start + size <= start {
        return Err(-22);
    }
    if pgoff.checked_add(size >> PAGE_SHIFT).is_none() {
        return Err(-22);
    }
    let mut found: Option<VmArea> = None;
    mm.for_each_vma(&mut |v| {
        if found.is_none() && v.vm_start <= start && start < v.vm_end {
            found = Some(*v);
        }
    });
    let Some(vma) = found else {
        return Err(-22);
    };
    if vma.vm_flags & VM_SHARED == 0 || vma.vm_file == 0 {
        return Err(-22);
    }
    // Multi-VMA range: every VMA up to `end`
    // must be contiguous, same file, same flags.
    let end = start + size;
    let mut cursor = vma;
    while cursor.vm_end < end {
        let mut next: Option<VmArea> = None;
        mm.for_each_vma(&mut |v| {
            if next.is_none() && v.vm_start == cursor.vm_end {
                next = Some(*v);
            }
        });
        let Some(next) = next else {
            return Err(-22);
        };
        if next.vm_file != vma.vm_file || next.vm_flags != vma.vm_flags {
            return Err(-22);
        }
        cursor = next;
    }
    let mut new_prot = 0;
    if vma.vm_flags & VM_READ != 0 {
        new_prot |= PROT_READ;
    }
    if vma.vm_flags & VM_WRITE != 0 {
        new_prot |= PROT_WRITE;
    }
    if vma.vm_flags & VM_EXEC != 0 {
        new_prot |= PROT_EXEC;
    }
    let mut new_flags = flags & MAP_NONBLOCK;
    new_flags |= MAP_SHARED | MAP_FIXED | MAP_POPULATE;
    if vma.vm_flags & VM_LOCKED != 0 {
        new_flags |= MAP_LOCKED;
    }
    let file_state = FileMap {
        f_mode: FMODE_READ | FMODE_WRITE,
        can_mmap: true,
        ..Default::default()
    };
    do_mmap_file(
        mm,
        vma.vm_file,
        start,
        size,
        new_prot,
        new_flags,
        pgoff,
        max_map_count,
        false,
        &file_state,
    )
    .map(|_| ())
}

/// `vm_mmap_pgoff()` (mm/util.c:565): the
/// locking / security / fsnotify seams are
/// 0 in this model; dispatch to `do_mmap`
/// (anonymous) or `do_mmap_file`.
#[allow(clippy::too_many_arguments)] // the pinned vm_mmap_pgoff context
pub fn vm_mmap_pgoff<S: VmaStore>(
    mm: &mut S,
    file: Option<(usize, &FileMap)>,
    addr: u64,
    len: u64,
    prot: u32,
    flags: u32,
    pgoff: u64,
    max_map_count: usize,
    read_implies_exec: bool,
) -> Result<u64, i32> {
    match file {
        Some((handle, fm)) => do_mmap_file(
            mm,
            handle,
            addr,
            len,
            prot,
            flags,
            pgoff,
            max_map_count,
            read_implies_exec,
            fm,
        ),
        None => do_mmap(
            mm,
            0,
            addr,
            len,
            prot,
            flags,
            pgoff,
            max_map_count,
            read_implies_exec,
        ),
    }
}

/// `vm_mmap()` (mm/util.c:608): byte-offset
/// form. Offset overflow against
/// `PAGE_ALIGN(len)` and a non-page-aligned
/// offset are `-EINVAL`; the pgoff is
/// `offset >> PAGE_SHIFT`.
#[allow(clippy::too_many_arguments)] // the pinned vm_mmap context
pub fn vm_mmap<S: VmaStore>(
    mm: &mut S,
    file: Option<(usize, &FileMap)>,
    addr: u64,
    len: u64,
    prot: u32,
    flags: u32,
    offset: u64,
    max_map_count: usize,
    read_implies_exec: bool,
) -> Result<u64, i32> {
    if offset.checked_add(page_align(len)).is_none() || offset & (PAGE_SIZE - 1) != 0 {
        return Err(-22); // -EINVAL
    }
    vm_mmap_pgoff(
        mm,
        file,
        addr,
        len,
        prot,
        flags,
        offset >> PAGE_SHIFT,
        max_map_count,
        read_implies_exec,
    )
}

/// `do_mmap()` (mm/mmap.c:338) validation legs:
/// `len == 0` → `-EINVAL`, `PAGE_ALIGN` overflow
/// → `-ENOMEM`, `pgoff` overflow → `-EOVERFLOW`,
/// `map_count` over the sysctl limit → `-ENOMEM`,
/// then address selection and region insertion.
/// `personality_read_implies_exec` models
/// `READ_IMPLIES_EXEC` (no `path_noexec` in the
/// model, so exec is always added). `file_state`
/// runs the `mmap_region` file legs when mapping
/// a backing file.
#[allow(clippy::too_many_arguments)] // the pinned do_mmap context
fn do_mmap_inner<S: VmaStore>(
    mm: &mut S,
    file: usize,
    addr: u64,
    len: u64,
    prot: u32,
    flags: u32,
    pgoff: u64,
    max_map_count: usize,
    read_implies_exec: bool,
    file_state: Option<&FileMap>,
) -> Result<u64, i32> {
    if len == 0 {
        return Err(-22); // -EINVAL
    }
    let mut prot = prot;
    if prot & PROT_READ != 0 && read_implies_exec {
        prot |= PROT_EXEC;
    }
    let mut flags = flags;
    let noreplace = flags & MAP_FIXED_NOREPLACE != 0;
    if noreplace {
        flags |= MAP_FIXED;
    }
    let len = page_align(len);
    if len == 0 {
        return Err(-12);
    }
    if pgoff.checked_add(len >> PAGE_SHIFT).is_none() {
        return Err(-75); // -EOVERFLOW
    }
    if mm.map_count() > max_map_count {
        return Err(-12);
    }
    let start = if flags & MAP_FIXED != 0 {
        page_align(addr)
    } else if flags & MAP_32BIT != 0 {
        match get_unmapped_area_32bit(mm, len) {
            Some(a) => a,
            None => return Err(-12),
        }
    } else {
        let mut a = match get_unmapped_area(mm, addr, len) {
            Some(a) => a,
            None => return Err(-12),
        };
        // `MAP_ABOVE4G`: the search low limit is
        // 4 GiB; retry from there if the first
        // fit landed below it, and never return
        // an address below the limit.
        if flags & MAP_ABOVE4G != 0 && a < SZ_4G {
            a = match get_unmapped_area(mm, SZ_4G, len) {
                Some(a) => a,
                None => return Err(-12),
            };
            if a < SZ_4G {
                return Err(-12);
            }
        }
        a
    };
    let end = start.checked_add(len).ok_or(-12)?;
    if end > mm.task_size() {
        return Err(-12);
    }
    if flags & MAP_FIXED != 0 {
        if noreplace && mm.find_vma_intersection(start, end).is_some() {
            return Err(-17); // -EEXIST
        }
        // `unmap_region`: clear any existing
        // mappings in the fixed range first.
        if mm.find_vma_intersection(start, end).is_some() {
            do_munmap(mm, start, len)?;
        }
    }
    let mut vm_flags = vm_flags_from(prot, flags);
    let mut pgoff = pgoff;
    match file_state {
        Some(fm) => match flags & MAP_TYPE {
            MAP_SHARED => {
                if fm.is_swapfile {
                    return Err(-26); // -ETXTBSY
                }
                if fm.is_append && fm.f_mode & FMODE_WRITE != 0 {
                    return Err(-13); // -EACCES
                }
                vm_flags |= VM_SHARED | VM_MAYSHARE;
                if fm.f_mode & FMODE_WRITE == 0 {
                    vm_flags &= !(VM_MAYWRITE | VM_SHARED);
                }
            }
            MAP_PRIVATE => {
                if fm.f_mode & FMODE_READ == 0 {
                    return Err(-13); // -EACCES
                }
                if fm.noexec {
                    if vm_flags & VM_EXEC != 0 {
                        return Err(-1); // -EPERM
                    }
                    vm_flags &= !VM_MAYEXEC;
                }
                if !fm.can_mmap {
                    return Err(-19); // -ENODEV
                }
                if vm_flags & VM_GROWSDOWN != 0 {
                    return Err(-22); // -EINVAL
                }
            }
            _ => return Err(-22), // -EINVAL
        },
        None => {
            // Anonymous `MAP_SHARED` ignores `pgoff`.
            if flags & MAP_TYPE == MAP_SHARED {
                pgoff = 0;
            }
        }
    }
    if let Some(fm) = file_state {
        if fm.seals_err != 0 {
            return Err(fm.seals_err);
        }
    }
    mmap_region(mm, start, end, vm_flags, pgoff, file)
}

/// Anonymous `do_mmap()` (see `do_mmap_inner`).
#[allow(clippy::too_many_arguments)] // the pinned do_mmap context
pub fn do_mmap<S: VmaStore>(
    mm: &mut S,
    file: usize,
    addr: u64,
    len: u64,
    prot: u32,
    flags: u32,
    pgoff: u64,
    max_map_count: usize,
    read_implies_exec: bool,
) -> Result<u64, i32> {
    do_mmap_inner(
        mm,
        file,
        addr,
        len,
        prot,
        flags,
        pgoff,
        max_map_count,
        read_implies_exec,
        None,
    )
}

/// `do_mmap()` mapping a backing file, running
/// the `mmap_region` file legs.
#[allow(clippy::too_many_arguments)] // the pinned do_mmap context
pub fn do_mmap_file<S: VmaStore>(
    mm: &mut S,
    file: usize,
    addr: u64,
    len: u64,
    prot: u32,
    flags: u32,
    pgoff: u64,
    max_map_count: usize,
    read_implies_exec: bool,
    file_state: &FileMap,
) -> Result<u64, i32> {
    do_mmap_inner(
        mm,
        file,
        addr,
        len,
        prot,
        flags,
        pgoff,
        max_map_count,
        read_implies_exec,
        Some(file_state),
    )
}
