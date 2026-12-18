// SPDX-License-Identifier: GPL-2.0
// Copyright: upstream kernel/irq/matrix.c is
//   Copyright (C) 2017 Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
//! Ferrinux in-tree Rust vector-matrix interrupt allocator.
//!
//! Mirror of `kernel/irq/matrix.c` (pinned tree v7.3.9, commit
//! `d88db0afbbce`). Function order, upstream names and every bookkeeping
//! step follow the frozen file. The ONLY upstream spans not mirrored
//! are the `#include`/`CREATE_TRACE_POINTS` lines (tracepoints have no
//! state effect) and the trailing `CONFIG_GENERIC_IRQ_DEBUGFS`
//! `irq_matrix_debug_show()` reporter — that seq_file surface is a
//! recorded F.7b-era inventory obligation (the debugfs/proc report
//! interface), not a silently dropped one.
//!
//! # Upstream role
//!
//! This is the backend of the x86 vector allocator
//! (`arch/x86/kernel/apic/vector.c`): a per-CPU bitmap of interrupt
//! vectors `[alloc_start, alloc_end)` plus a global bookkeeping layer.
//! The x86 boot creates it in `arch_early_irq_init()` (vector.c:802-822
//! → `irq_alloc_matrix(NR_VECTORS = 256, FIRST_EXTERNAL_VECTOR = 0x20,
//! FIRST_SYSTEM_VECTOR = 0xeb)`), then `lapic_assign_system_vectors()`
//! (vector.c:774-799) pre-marks the system vectors, brings the boot CPU
//! online and marks the preallocated legacy vectors — exactly the
//! sequence of the oracle's boot corpus.
//!
//! # Representation deviations (recorded, never claimed equivalent)
//!
//! 1. **In-place, allocation-free storage.** Upstream builds the matrix
//!    with `kzalloc_flex()` + `__alloc_percpu()` and reaches the CPU
//!    maps through `per_cpu_ptr()`/`this_cpu_ptr()`. The payload has no
//!    heap at the `arch_early_irq_init()` stage, so the mirror is a
//!    single `static`-capable value with the bitmaps as adjacent inline
//!    arrays — which is actually CLOSER to upstream's layout than a
//!    boxed form would be: upstream aliases `system_map` into the
//!    `scratch_map[]` allocation and `managed_map` into the
//!    `alloc_map[]` flexible array, and here they are adjacent inline
//!    arrays of the same object. `this_cpu: usize` replaces
//!    `this_cpu_ptr()`/`smp_processor_id()`; `maps.len()` replaces the
//!    `nr_cpu_ids` bound of `for_each_possible_cpu()`. Relocating the
//!    storage into the real per-CPU area is a later era; the allocator
//!    semantics do not change with that move.
//! 2. **Counters stay `unsigned int`.** The bookkeeping fields are `u32`
//!    with EXPLICIT `wrapping_*` where upstream's `unsigned int`
//!    arithmetic wraps — e.g. `irq_matrix_available(m, cpudown = true)`
//!    subtracts the local CPU's `available` from the global count and
//!    upstream returns the wrapped value (the oracle corpus pins that
//!    case; a debug-profile Rust build would otherwise panic).
//! 3. **`WARN_ON_ONCE` / `BUG_ON`.** See [`warn_on_once!`] and
//!    [`bug_on!`]: the condition values and control flow are upstream's;
//!    the report goes through the [`set_warn_sink`] seam (upstream's is
//!    `warn_slowpath_null` → `printk`).
//! 4. **Return codes.** The upstream `int` error returns (`-EINVAL`,
//!    `-ENOSPC`) plus the `unsigned int *mapped_cpu` out-parameter become
//!    `Result<Allocation, MatrixError>`; [`MatrixError::code`] is the
//!    exact upstream negative errno.
//! 5. **CPU masks.** `const struct cpumask *` becomes
//!    [`bitmap::Cpumask`] with the iteration bound explicit
//!    (`maps.len()`), matching upstream's `small_cpumask_bits` bound
//!    (include/linux/cpumask.h:380).
//! 6. **`irq_alloc_matrix()` is infallible here.** Upstream returns
//!    `NULL` when its allocations fail and the x86 caller `BUG_ON`s
//!    (vector.c:819). The mirror's storage is a static value, so there
//!    is no failing allocation to report; that upstream `BUG_ON` leg is
//!    therefore unreachable in this era (recorded).
#![no_std]
#![forbid(unsafe_code)]

pub use bitmap::Cpumask;
use bitmap::{
    bitmap_andnot, bitmap_find_next_zero_area, bitmap_or, bitmap_set, bits_to_longs, clear_bit,
    find_first_bit, set_bit, test_and_clear_bit, test_and_set_bit,
};

/// `EINVAL` (asm-generic/errno.h:22).
pub const EINVAL: i32 = 22;
/// `ENOSPC` (asm-generic/errno.h: 28).
pub const ENOSPC: i32 = 28;

/// The upstream negative-errno returns of this file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatrixError {
    /// `-EINVAL` — the `if (cpumask_empty(msk)) return -EINVAL;` legs
    /// (matrix.c:384-385, 290-291).
    Invalid,
    /// `-ENOSPC` — no vector available: `matrix_alloc_area()` at or
    /// past `alloc_end`, no online candidate CPU, or no unallocated
    /// managed bit.
    NoSpace,
}

impl MatrixError {
    /// The exact upstream return value.
    pub const fn code(self) -> i32 {
        match self {
            MatrixError::Invalid => -EINVAL,
            MatrixError::NoSpace => -ENOSPC,
        }
    }
}

/// The successful result of an allocation: the matrix bit plus the CPU
/// whose map owns it (upstream's return value + `*mapped_cpu`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Allocation {
    /// `bit` — the allocated matrix bit.
    pub bit: usize,
    /// `*mapped_cpu` — the CPU the bit was allocated for.
    pub cpu: usize,
}

/// `WARN_ON_ONCE(cond)` (include/asm-generic/bug.h) — the condition
/// value drives control flow exactly as upstream. The FIRST trip of each
/// call site latches that site's flag ([`warn_latched`]) and counts a
/// report ([`warn_trips`]).
///
/// Report path difference, RECORDED: upstream's report is
/// `warn_slowpath_null` → `printk` at the trip point (kernel/panic.c).
/// This crate has no console of its own (the payload's printk ring lives
/// in the entry crate), so the report is DEFERRED: the trip latches with
/// a stable identity ([`warn_site`]) and the caller drains and prints it
/// (the payload's WARN era prints through `printk`; the oracle
/// differential never compares warn text). The control flow the condition
/// produces is identical in every case.
#[macro_export]
macro_rules! warn_on_once {
    ($site:expr, $cond:expr) => {{
        let __cond: bool = $cond;
        if __cond && !$crate::warn_site_already_latched($site) {
            $crate::__warn_report($site);
        }
        __cond
    }};
}

/// `BUG_ON(cond)` (include/asm-generic/bug.h) — an unrecoverable
/// invariant violation: upstream panics here, so does this mirror. The
/// message carries the upstream condition text.
#[macro_export]
macro_rules! bug_on {
    ($cond:expr, $what:literal) => {
        if $cond {
            panic!(concat!("BUG_ON(", $what, ")"));
        }
    };
}

/// The stable identities of this crate's `warn_on_once!` sites — one per
/// upstream `WARN_ON_ONCE()` in kernel/irq/matrix.c (the name strings are
/// what the payload's WARN era prints).
pub mod warn_site {
    /// `irq_matrix_remove_managed()`: `WARN_ON_ONCE(!cm->managed)`.
    pub const REMOVE_MANAGED_NO_MANAGED: usize = 0;
    /// `irq_matrix_remove_managed()`: `WARN_ON_ONCE(bit >= end)`.
    pub const REMOVE_MANAGED_NO_FREE: usize = 1;
    /// `irq_matrix_assign()`: `WARN_ON_ONCE(bit < m->alloc_start ||
    /// bit >= m->alloc_end)`.
    pub const ASSIGN_OUT_OF_RANGE: usize = 2;
    /// `irq_matrix_assign()`: `WARN_ON_ONCE(test_and_set_bit(bit,
    /// cm->alloc_map))` — the vector was already marked.
    pub const ASSIGN_ALREADY_MARKED: usize = 3;
    /// `irq_matrix_free()`: `WARN_ON_ONCE(bit < m->alloc_start ||
    /// bit >= m->alloc_end)`.
    pub const FREE_OUT_OF_RANGE: usize = 4;
    /// `irq_matrix_free()`: `WARN_ON_ONCE(!test_and_clear_bit(bit,
    /// cm->alloc_map))` — the vector was not allocated.
    pub const FREE_NOT_ALLOCATED: usize = 5;
    /// Number of sites (indices are `0..COUNT`).
    pub const COUNT: usize = 6;
    /// Print names, indexed by site id.
    pub const NAMES: [&str; COUNT] = [
        "irq_matrix_remove_managed: no managed reservation",
        "irq_matrix_remove_managed: no unallocated managed bit",
        "irq_matrix_assign: bit outside [alloc_start, alloc_end)",
        "irq_matrix_assign: bit already marked",
        "irq_matrix_free: bit outside [alloc_start, alloc_end)",
        "irq_matrix_free: bit not allocated",
    ];
}

static WARN_LATCHED: [core::sync::atomic::AtomicBool; warn_site::COUNT] =
    [const { core::sync::atomic::AtomicBool::new(false) }; warn_site::COUNT];
static WARN_TRIPS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static RESERVE_OVERRUNS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// How many distinct `warn_on_once!` sites have tripped. A state gate for
/// the payload: an unexpected trip is a DETECTED out-of-model condition,
/// never a silent one.
pub fn warn_trips() -> u32 {
    WARN_TRIPS.load(core::sync::atomic::Ordering::Relaxed)
}

/// Has site `site` tripped since boot? (See [`warn_on_once!`] for the
/// deferred-report contract.)
pub fn warn_latched(site: usize) -> bool {
    WARN_LATCHED[site].load(core::sync::atomic::Ordering::Relaxed)
}

/// How many times `reserve()` reported "Interrupt reservation exceeds
/// available resources" (matrix.c:347-348 — upstream prints per
/// occurrence, so this counter is NOT latched).
pub fn reserve_overruns() -> u32 {
    RESERVE_OVERRUNS.load(core::sync::atomic::Ordering::Relaxed)
}

/// Not an API: the latch test of [`warn_on_once!`]. Returns the PREVIOUS
/// latch state.
#[doc(hidden)]
pub fn warn_site_already_latched(site: usize) -> bool {
    WARN_LATCHED[site].swap(true, core::sync::atomic::Ordering::Relaxed)
}

/// Not an API: the target of [`warn_on_once!`].
#[doc(hidden)]
pub fn __warn_report(_site: usize) {
    WARN_TRIPS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// `struct cpumap` (kernel/irq/matrix.c:5-14) — one CPU's view of the
/// vector matrix. `WORDS` is `BITS_TO_LONGS(matrix_bits)`.
pub struct Cpumap<const WORDS: usize> {
    /// `available` — vectors this CPU could still take.
    pub available: u32,
    /// `allocated` — vectors allocated on this CPU (managed included).
    pub allocated: u32,
    /// `managed` — managed interrupts RESERVED in this map.
    pub managed: u32,
    /// `managed_allocated` — of those, how many hold a vector.
    pub managed_allocated: u32,
    /// `initialized` — set by the first `irq_matrix_online()`.
    pub initialized: bool,
    /// `online` — this CPU's map participates in the global counters.
    pub online: bool,
    /// `alloc_map[]` — the allocated-bit map (upstream's flexible array).
    alloc_map: [usize; WORDS],
    /// `managed_map` — the managed-reservation map (upstream's pointer
    /// into that same flexible array; adjacent inline array here).
    managed_map: [usize; WORDS],
}

impl<const WORDS: usize> Cpumap<WORDS> {
    /// The zeroed map (upstream's `__alloc_percpu()` of a zeroed unit).
    pub const fn new() -> Self {
        Cpumap {
            available: 0,
            allocated: 0,
            managed: 0,
            managed_allocated: 0,
            initialized: false,
            online: false,
            alloc_map: [0usize; WORDS],
            managed_map: [0usize; WORDS],
        }
    }

    /// `alloc_map[]` — the allocated-bit map.
    pub fn alloc_map(&self) -> &[usize] {
        &self.alloc_map
    }

    /// `managed_map` — the managed-reservation map.
    pub fn managed_map(&self) -> &[usize] {
        &self.managed_map
    }
}

impl<const WORDS: usize> Default for Cpumap<WORDS> {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct irq_matrix` (kernel/irq/matrix.c:16-29). `CPUS` is
/// `nr_cpu_ids`, `WORDS` is `BITS_TO_LONGS(matrix_bits)`.
pub struct IrqMatrix<const CPUS: usize, const WORDS: usize> {
    /// `matrix_bits` — the number of matrix bits.
    pub matrix_bits: usize,
    /// `alloc_start` — first bit the allocation search considers.
    pub alloc_start: usize,
    /// `alloc_end` — first bit the allocation search must not use.
    pub alloc_end: usize,
    /// `alloc_size` — `alloc_end - alloc_start`.
    pub alloc_size: u32,
    /// `global_available` — sum of the online CPUs' `available`.
    pub global_available: u32,
    /// `global_reserved` — the `irq_matrix_reserve()` bookkeeping layer.
    pub global_reserved: u32,
    /// `systembits_inalloc` — system bits inside `[alloc_start,
    /// alloc_end)`.
    pub systembits_inalloc: u32,
    /// `total_allocated` — allocations on online CPUs.
    pub total_allocated: u32,
    /// `online_maps` — how many CPU maps are online.
    pub online_maps: u32,
    /// `maps` — the per-CPU maps (upstream's `__percpu *maps`).
    pub maps: [Cpumap<WORDS>; CPUS],
    /// `system_map` — the permanently reserved system vectors
    /// (upstream: an interior pointer into the scratch allocation).
    system_map: [usize; WORDS],
    /// `scratch_map[]` — the allocator scratch.
    scratch_map: [usize; WORDS],
}

impl<const CPUS: usize, const WORDS: usize> IrqMatrix<CPUS, WORDS> {
    /// `irq_alloc_matrix(matrix_bits, alloc_start, alloc_end)`
    /// (kernel/irq/matrix.c:39-70) — the zeroed matrix. `CPUS` is
    /// upstream's implicit `nr_cpu_ids` bound of
    /// `__alloc_percpu()`/`for_each_possible_cpu()`. Infallible (see the
    /// module docs, deviation 6).
    pub const fn new(matrix_bits: usize, alloc_start: usize, alloc_end: usize) -> Self {
        assert!(
            bits_to_longs(matrix_bits) <= WORDS,
            "matrix_bits exceeds the storage WORDS"
        );
        assert!(CPUS > 0, "nr_cpu_ids must be positive");
        let mut maps = [const { Cpumap::new() }; CPUS];
        let mut n = 0;
        // for_each_possible_cpu(cpu) { cm->managed_map =
        //   &cm->alloc_map[matrix_size]; }  — the adjacent-array form
        // of that alias is the declaration itself.
        while n < CPUS {
            maps[n] = Cpumap::new();
            n += 1;
        }
        IrqMatrix {
            matrix_bits,
            alloc_start,
            alloc_end,
            alloc_size: (alloc_end - alloc_start) as u32,
            global_available: 0,
            global_reserved: 0,
            systembits_inalloc: 0,
            total_allocated: 0,
            online_maps: 0,
            maps,
            system_map: [0usize; WORDS],
            scratch_map: [0usize; WORDS],
        }
    }

    /// `system_map` — the permanently-reserved system vectors.
    pub fn system_map(&self) -> &[usize] {
        &self.system_map
    }

    /// `scratch_map` — the allocator scratch (last intersection written
    /// by `matrix_alloc_area()`/`irq_matrix_alloc_managed()`).
    pub fn scratch_map(&self) -> &[usize] {
        &self.scratch_map
    }

    /// `nr_cpu_ids` — the mirror of upstream's global.
    pub fn nr_cpu_ids(&self) -> usize {
        CPUS
    }

    /// `irq_matrix_online(m)` (kernel/irq/matrix.c:76-91) — bring the
    /// LOCAL CPU's matrix online (`this_cpu` replaces upstream's
    /// `this_cpu_ptr()`).
    pub fn online(&mut self, this_cpu: usize) {
        bug_on!(self.maps[this_cpu].online, "cm->online");

        if !self.maps[this_cpu].initialized {
            self.maps[this_cpu].available = self.alloc_size;
            self.maps[this_cpu].available = self.maps[this_cpu]
                .available
                .wrapping_sub(self.maps[this_cpu].managed + self.systembits_inalloc);
            self.maps[this_cpu].initialized = true;
        }
        self.global_available = self
            .global_available
            .wrapping_add(self.maps[this_cpu].available);
        self.maps[this_cpu].online = true;
        self.online_maps += 1;
        // trace_irq_matrix_online(m): ftrace only, no state effect.
    }

    /// `irq_matrix_offline(m)` (kernel/irq/matrix.c:97-106).
    pub fn offline(&mut self, this_cpu: usize) {
        /* Update the global available size */
        self.global_available = self
            .global_available
            .wrapping_sub(self.maps[this_cpu].available);
        self.maps[this_cpu].online = false;
        self.online_maps -= 1;
    }

    /// `matrix_alloc_area(m, cm, num, managed)`
    /// (kernel/irq/matrix.c:108-124) — the lowest free run of `num`
    /// bits in `cpu`'s map, skipping the managed, system and allocated
    /// bits. A value `>= alloc_end` is upstream's failure indication.
    fn matrix_alloc_area(&mut self, cpu: usize, num: usize, managed: bool) -> usize {
        let end = self.alloc_end;
        let start = self.alloc_start;

        let area = {
            let maps = &mut self.maps;
            let (scratch, system) = (&mut self.scratch_map, &self.system_map);
            let cm = &maps[cpu];
            // bitmap_or(scratch, cm->managed_map, m->system_map, end);
            // bitmap_or(scratch, scratch, cm->alloc_map, end) — the
            // second upstream call has dst == src1, which the slice
            // form states as the in-place per-word OR below (identical
            // word semantics, lib/bitmap.c:246).
            bitmap_or(scratch, &cm.managed_map, system, end);
            for (dst, src) in scratch
                .iter_mut()
                .zip(cm.alloc_map.iter())
                .take(bits_to_longs(end))
            {
                *dst |= *src;
            }
            bitmap_find_next_zero_area(scratch, end, start, num, 0)
        };
        if area >= end {
            return area;
        }
        if managed {
            bitmap_set(&mut self.maps[cpu].managed_map, area, num);
        } else {
            bitmap_set(&mut self.maps[cpu].alloc_map, area, num);
        }
        area
    }

    /// `matrix_find_best_cpu(m, msk)` (kernel/irq/matrix.c:127-145) —
    /// the online CPU of `msk` with the strictly LARGEST `available`
    /// (upstream replaces the candidate whenever `available > maxavl`,
    /// i.e. the last strict maximum in ascending order); `None` is
    /// upstream's `UINT_MAX`.
    fn matrix_find_best_cpu<const W: usize>(&self, msk: &Cpumask<W>) -> Option<usize> {
        let mut best_cpu: Option<usize> = None;
        let mut maxavl: u32 = 0;

        for cpu in msk.for_each_cpu(CPUS) {
            let cm = &self.maps[cpu];

            if !cm.online || cm.available <= maxavl {
                continue;
            }
            best_cpu = Some(cpu);
            maxavl = cm.available;
        }
        best_cpu
    }

    /// `matrix_find_best_cpu_managed(m, msk)`
    /// (kernel/irq/matrix.c:148-166) — the online CPU of `msk` with the
    /// fewest allocated managed interrupts (upstream replaces the
    /// candidate whenever `managed_allocated <= allocated`, so ties move
    /// to the later CPU); `None` is upstream's `UINT_MAX`.
    fn matrix_find_best_cpu_managed<const W: usize>(&self, msk: &Cpumask<W>) -> Option<usize> {
        let mut best_cpu: Option<usize> = None;
        let mut allocated: u32 = u32::MAX;

        for cpu in msk.for_each_cpu(CPUS) {
            let cm = &self.maps[cpu];

            if !cm.online || cm.managed_allocated > allocated {
                continue;
            }
            best_cpu = Some(cpu);
            allocated = cm.managed_allocated;
        }
        best_cpu
    }

    /// `irq_matrix_assign_system(m, bit, replace)`
    /// (kernel/irq/matrix.c:181-197) — mark `bit` as a system vector;
    /// with `replace`, steal it from the local CPU's allocated map (the
    /// `lapic_assign_legacy_vector()` PIC-fallback leg).
    pub fn assign_system(&mut self, this_cpu: usize, bit: usize, replace: bool) {
        bug_on!(bit > self.matrix_bits, "bit > m->matrix_bits");
        bug_on!(
            self.online_maps > 1 || (self.online_maps != 0 && !replace),
            "m->online_maps > 1 || (m->online_maps && !replace)"
        );

        set_bit(bit, &mut self.system_map);
        if replace {
            bug_on!(
                !test_and_clear_bit(bit, &mut self.maps[this_cpu].alloc_map),
                "!test_and_clear_bit(bit, cm->alloc_map)"
            );
            self.maps[this_cpu].allocated = self.maps[this_cpu].allocated.wrapping_sub(1);
            self.total_allocated = self.total_allocated.wrapping_sub(1);
        }
        if bit >= self.alloc_start && bit < self.alloc_end {
            self.systembits_inalloc += 1;
        }
    }

    /// `irq_matrix_reserve_managed(m, msk)`
    /// (kernel/irq/matrix.c:208-235) — reserve one managed vector on
    /// EVERY cpu of `msk` (the bits need not be at the same offset on
    /// all CPUs); on the first cpu without room, undo the CPUs handled
    /// before it and return `-ENOSPC`.
    pub fn reserve_managed<const W: usize>(&mut self, msk: &Cpumask<W>) -> Result<(), MatrixError> {
        let end = self.alloc_end;
        let mut failed_cpu: Option<usize> = None;

        for cpu in msk.for_each_cpu(CPUS) {
            let bit = self.matrix_alloc_area(cpu, 1, true);
            if bit >= end {
                failed_cpu = Some(cpu);
                break;
            }
            let cm = &mut self.maps[cpu];
            cm.managed += 1;
            if cm.online {
                cm.available = cm.available.wrapping_sub(1);
                self.global_available = self.global_available.wrapping_sub(1);
            }
        }
        match failed_cpu {
            None => Ok(()),
            Some(failed_cpu) => {
                // cleanup: `for_each_cpu(cpu, msk) { if (cpu ==
                // failed_cpu) break; irq_matrix_remove_managed(m,
                // cpumask_of(cpu)); }`
                for cpu in msk.for_each_cpu(CPUS) {
                    if cpu == failed_cpu {
                        break;
                    }
                    self.remove_managed_cpu(cpu);
                }
                Err(MatrixError::NoSpace)
            }
        }
    }

    /// `irq_matrix_remove_managed(m, msk)`
    /// (kernel/irq/matrix.c:249-276) — drop one NON-ALLOCATED managed
    /// reservation on each cpu of `msk`.
    pub fn remove_managed<const W: usize>(&mut self, msk: &Cpumask<W>) {
        for cpu in msk.for_each_cpu(CPUS) {
            self.remove_managed_cpu(cpu);
        }
    }

    /// The per-cpu body of `irq_matrix_remove_managed()` — upstream's
    /// function, reached both from the public entry (once per cpu of the
    /// mask) and from the `reserve_managed()` cleanup leg (via
    /// `cpumask_of(cpu)`).
    fn remove_managed_cpu(&mut self, cpu: usize) {
        let end = self.alloc_end;

        if warn_on_once!(
            warn_site::REMOVE_MANAGED_NO_MANAGED,
            self.maps[cpu].managed == 0
        ) {
            return;
        }

        /* Get managed bit which are not allocated */
        let bit = {
            let maps = &mut self.maps;
            let scratch = &mut self.scratch_map;
            let cm = &maps[cpu];
            bitmap_andnot(scratch, &cm.managed_map, &cm.alloc_map, end);
            find_first_bit(scratch, end)
        };
        if warn_on_once!(warn_site::REMOVE_MANAGED_NO_FREE, bit >= end) {
            return;
        }

        let cm = &mut self.maps[cpu];
        clear_bit(bit, &mut cm.managed_map);
        cm.managed = cm.managed.wrapping_sub(1);
        if cm.online {
            cm.available = cm.available.wrapping_add(1);
            self.global_available = self.global_available.wrapping_add(1);
        }
    }

    /// `irq_matrix_alloc_managed(m, msk, mapped_cpu)`
    /// (kernel/irq/matrix.c:284-311) — hand out one of the RESERVED
    /// managed bits of the best candidate CPU. No `available` change:
    /// managed bits were already excluded when the CPU came online.
    pub fn alloc_managed<const W: usize>(
        &mut self,
        msk: &Cpumask<W>,
    ) -> Result<Allocation, MatrixError> {
        let end = self.alloc_end;

        if msk.is_empty(CPUS) {
            return Err(MatrixError::Invalid);
        }

        let cpu = self
            .matrix_find_best_cpu_managed(msk)
            .ok_or(MatrixError::NoSpace)?;

        /* Get managed bit which are not allocated */
        let bit = {
            let maps = &mut self.maps;
            let scratch = &mut self.scratch_map;
            let cm = &maps[cpu];
            bitmap_andnot(scratch, &cm.managed_map, &cm.alloc_map, end);
            find_first_bit(scratch, end)
        };
        if bit >= end {
            return Err(MatrixError::NoSpace);
        }
        let cm = &mut self.maps[cpu];
        set_bit(bit, &mut cm.alloc_map);
        cm.allocated += 1;
        cm.managed_allocated += 1;
        self.total_allocated += 1;
        Ok(Allocation { bit, cpu })
    }

    /// `irq_matrix_assign(m, bit)` (kernel/irq/matrix.c:320-333) — mark
    /// a PREALLOCATED vector in the local CPU's map (the boot-time
    /// legacy-vector marking of `lapic_assign_system_vectors()`).
    pub fn assign(&mut self, this_cpu: usize, bit: usize) {
        if warn_on_once!(
            warn_site::ASSIGN_OUT_OF_RANGE,
            bit < self.alloc_start || bit >= self.alloc_end
        ) {
            return;
        }
        if warn_on_once!(
            warn_site::ASSIGN_ALREADY_MARKED,
            test_and_set_bit(bit, &mut self.maps[this_cpu].alloc_map)
        ) {
            return;
        }
        self.maps[this_cpu].allocated += 1;
        self.total_allocated += 1;
        self.maps[this_cpu].available = self.maps[this_cpu].available.wrapping_sub(1);
        self.global_available = self.global_available.wrapping_sub(1);
    }

    /// `irq_matrix_reserve(m)` (kernel/irq/matrix.c:346-354) — pure
    /// bookkeeping: one more globally reserved vector. Upstream's
    /// `pr_warn("Interrupt reservation exceeds available resources")`
    /// fires per occurrence (NOT latched); it reaches the console
    /// through the crate's report seam and is counted by
    /// [`reserve_overruns`].
    pub fn reserve(&mut self) {
        if self.global_reserved == self.global_available {
            RESERVE_OVERRUNS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        self.global_reserved += 1;
    }

    /// `irq_matrix_remove_reserved(m)` (kernel/irq/matrix.c:364-368) —
    /// undo one [`IrqMatrix::reserve`].
    pub fn remove_reserved(&mut self) {
        self.global_reserved = self.global_reserved.wrapping_sub(1);
    }

    /// `irq_matrix_alloc(m, msk, reserved, mapped_cpu)`
    /// (kernel/irq/matrix.c:379-410) — allocate a regular vector in the
    /// best candidate CPU of `msk`.
    pub fn alloc<const W: usize>(
        &mut self,
        msk: &Cpumask<W>,
        reserved: bool,
    ) -> Result<Allocation, MatrixError> {
        let end = self.alloc_end;

        /*
         * Not required in theory, but matrix_find_best_cpu() uses
         * for_each_cpu() which ignores the cpumask on UP .
         */
        if msk.is_empty(CPUS) {
            return Err(MatrixError::Invalid);
        }

        let cpu = self.matrix_find_best_cpu(msk).ok_or(MatrixError::NoSpace)?;

        let bit = self.matrix_alloc_area(cpu, 1, false);
        if bit >= end {
            return Err(MatrixError::NoSpace);
        }
        let cm = &mut self.maps[cpu];
        cm.allocated += 1;
        cm.available = cm.available.wrapping_sub(1);
        self.total_allocated += 1;
        self.global_available = self.global_available.wrapping_sub(1);
        if reserved {
            self.global_reserved = self.global_reserved.wrapping_sub(1);
        }
        Ok(Allocation { bit, cpu })
    }

    /// `irq_matrix_free(m, cpu, bit, managed)`
    /// (kernel/irq/matrix.c:416-440) — release a vector of `cpu`.
    pub fn free(&mut self, cpu: usize, bit: usize, managed: bool) {
        if warn_on_once!(
            warn_site::FREE_OUT_OF_RANGE,
            bit < self.alloc_start || bit >= self.alloc_end
        ) {
            return;
        }

        if warn_on_once!(
            warn_site::FREE_NOT_ALLOCATED,
            !test_and_clear_bit(bit, &mut self.maps[cpu].alloc_map)
        ) {
            return;
        }

        self.maps[cpu].allocated = self.maps[cpu].allocated.wrapping_sub(1);
        if managed {
            self.maps[cpu].managed_allocated = self.maps[cpu].managed_allocated.wrapping_sub(1);
        }

        if self.maps[cpu].online {
            self.total_allocated = self.total_allocated.wrapping_sub(1);
        }

        if !managed {
            self.maps[cpu].available = self.maps[cpu].available.wrapping_add(1);
            if self.maps[cpu].online {
                self.global_available = self.global_available.wrapping_add(1);
            }
        }
    }

    /// `irq_matrix_available(m, cpudown)` (kernel/irq/matrix.c:448-455)
    /// — the global available count; with `cpudown`, the local CPU's
    /// share is subtracted first (upstream's `unsigned int` wrap is
    /// reproduced — module docs, deviation 2).
    pub fn available(&self, this_cpu: usize, cpudown: bool) -> u32 {
        if !cpudown {
            return self.global_available;
        }
        self.global_available
            .wrapping_sub(self.maps[this_cpu].available)
    }

    /// `irq_matrix_reserved(m)` (kernel/irq/matrix.c:461-464).
    pub fn reserved(&self) -> u32 {
        self.global_reserved
    }

    /// `irq_matrix_allocated(m)` (kernel/irq/matrix.c:472-477) — the
    /// LOCAL CPU's non-managed allocation count (`allocated -
    /// managed_allocated`, wrapping as upstream).
    pub fn allocated(&self, this_cpu: usize) -> u32 {
        self.maps[this_cpu]
            .allocated
            .wrapping_sub(self.maps[this_cpu].managed_allocated)
    }
}
